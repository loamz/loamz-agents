#!/usr/bin/env python3
"""The gate for running workflows on Loamz Agents' durable runtime (docs/product/workflows-plan.md, W0). Measures, on this machine:

  1. waiting costs nothing: N workflows waiting for approval hold no worker slot, then all finish when approved;
  2. a workflow starts and finishes fast: p95 of start to answer, and steps per second, at a given concurrency;
  3. a worker killed with SIGKILL in the middle of a step: another worker finishes the workflow, the answer is not duplicated.

  uv run python scripts/workflow_gate.py                     # defaults (a laptop-sized run)
  uv run python scripts/workflow_gate.py --waiting 1000 --flows 500 --concurrency 20

Pass marks (the plan's; tune them with the owner): no slot held while waiting, p95 under 1.0 s, 50 steps/s on one worker, the killed worker's run resumes.
Exit code 0 when every mark is met. It uses only a throwaway SQLite database in a temporary folder.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import signal
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

from loamz.runtime.kernel.agents import STEP_TYPE, WorkflowAgent, step_factory, workflow_factory
from loamz.runtime.kernel.runtime import DataPayload, Message, RunContext
from loamz.runtime.kernel.runtime.runtime import Runtime
from loamz.runtime.kernel.types.identity import Actor
from loamz.runtime.kernel.types.run_status import RunId, RunStatus, new_run_id
from loamz.runtime.stores.store import AgentStore
from loamz.runtime.testing.runtime import runtime_store


async def executor(
    ctx: RunContext, agent: str, prompt: str, context: dict[str, Any]
) -> dict[str, Any]:
    """The host's executor for agent steps: the agent named "slow" takes 1.5 s, any other answers at once."""
    if agent == "slow":
        await asyncio.sleep(1.5)
    return {"text": f"got: {prompt}"}


def definition_wait() -> dict[str, Any]:
    return {
        "name": "wait",
        "steps": [
            {"id": "ask", "kind": "approval", "approvers": ["user:ana"]},
            {"id": "go", "kind": "set", "needs": ["ask"], "value": 1},
        ],
    }


def definition_fast() -> dict[str, Any]:
    return {
        "name": "fast",
        "steps": [
            {"id": "a", "kind": "set", "value": 1},
            {"id": "b", "kind": "agent", "agent": "echo", "prompt": "x", "needs": ["a"]},
            {"id": "c", "kind": "set", "value": {"ref": "steps.b.result.text"}, "needs": ["b"]},
        ],
    }


def definition_killed() -> dict[str, Any]:
    return {
        "name": "killed",
        "steps": [
            {"id": "slow", "kind": "agent", "agent": "slow", "prompt": "one"},
            {"id": "ask", "kind": "approval", "approvers": ["user:ana"], "needs": ["slow"]},
            {
                "id": "last",
                "kind": "agent",
                "agent": "echo",
                "prompt": "{{steps.slow.result.text}}",
                "needs": ["ask"],
            },
        ],
    }


async def submit(rt: Runtime, definition: dict[str, Any]) -> tuple[RunId, RunId, str]:
    agent = WorkflowAgent(
        name=new_run_id()
    )  # one actor address per workflow run: an address is a mailbox
    sentinel = new_run_id()
    msg = Message(
        target=agent.id,
        sender=Actor.user(),
        payload=DataPayload(data={"definition": definition, "params": {}}),
        reply_to=sentinel,
    )
    run_id = await rt.submit(agent.id, msg)
    return run_id, sentinel, msg.correlation_id


async def await_reply(
    store: Any, sentinel: RunId, cid: str, timeout: float
) -> dict[str, Any] | None:
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        payload = await store.consume(sentinel, f"reply:{cid}", f"gate:{sentinel}:{cid}")
        if payload is not None:
            return dict(payload)
        await asyncio.sleep(0.02)
    return None


async def await_entry(store: Any, run_id: RunId, kind: str, timeout: float) -> bool:
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if any(
            e.kind == kind for e in await store.read_events(run_id, from_seq=0, durable_only=True)
        ):
            return True
        await asyncio.sleep(0.05)
    return False


class Watcher:
    """One loop that asks the store, in one query, which of the workflow runs are over: hundreds of pollers would measure the database, not the engine."""

    def __init__(self, store: Any, every: float = 0.1) -> None:
        self._store, self._every = store, every
        self._waiting: dict[str, asyncio.Future[None]] = {}
        self._task: asyncio.Task[None] | None = None

    async def __aenter__(self) -> Watcher:
        self._task = asyncio.create_task(self._loop())
        return self

    async def __aexit__(self, *_: object) -> None:
        assert self._task
        self._task.cancel()

    def expect(self, run_id: RunId) -> asyncio.Future[None]:
        future: asyncio.Future[None] = asyncio.get_event_loop().create_future()
        self._waiting[str(run_id)] = future
        return future

    async def _loop(self) -> None:
        while True:
            if self._waiting:
                for run in await self._store.find_runs(active_only=False):
                    if run.agent.type != "workflow":
                        continue
                    future = self._waiting.get(str(run.run_id))
                    if (
                        future
                        and not future.done()
                        and run.status
                        in (RunStatus.COMPLETED, RunStatus.FAILED, RunStatus.CANCELLED)
                    ):
                        future.set_result(None)
            await asyncio.sleep(self._every)

    async def suspended(self) -> int:
        runs = await self._store.find_runs(active_only=True)
        return sum(
            1 for r in runs if r.agent.type == "workflow" and r.status == RunStatus.SUSPENDED
        )


def rss_mb() -> float:
    for line in Path("/proc/self/status").read_text().splitlines():
        if line.startswith("VmRSS:"):
            return int(line.split()[1]) / 1024
    return 0.0


async def runtime_at(folder: str, **options: Any) -> Runtime:
    rt = Runtime(AgentStore.at(Path(folder) / "agents.db"), owns_store=True, **options)
    rt.register_factory(STEP_TYPE, step_factory(executor))
    rt.register_factory("workflow", workflow_factory)
    await rt.start()
    return rt


async def measure_waiting(n: int) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="loamz-gate-") as folder:
        rt = await runtime_at(folder, max_concurrency=10)
        try:
            async with Watcher(rt.store) as watch:
                before = rss_mb()
                started = [await submit(rt, definition_wait()) for _ in range(n)]
                futures = [watch.expect(r) for r, _, _ in started]
                end = time.monotonic() + 120
                while time.monotonic() < end and await watch.suspended() < n:
                    await asyncio.sleep(0.25)
                waiting = await watch.suspended()
                held = len(rt._worker._tasks)  # noqa: SLF001 - the point is to count them
                memory = rss_mb() - before
                t0 = time.monotonic()
                for r, _, _ in started:
                    await rt.store.signal(r, "approval:ask", {"approved": True, "by": "user:ana"})
                await asyncio.wait(futures, timeout=120)
                resumed_in = time.monotonic() - t0
            replies = [await await_reply(rt.store, s, c, 5) for _, s, c in started]
            done = sum(1 for x in replies if x and x["status"] == "succeeded")
            return {
                "waiting": waiting,
                "slots_held": held,
                "memory_mb": round(memory, 1),
                "finished": done,
                "n": n,
                "all_resumed_in_s": round(resumed_in, 1),
            }
        finally:
            await rt.stop()


async def measure_speed(flows: int, concurrency: int) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="loamz-gate-") as folder:
        rt = await runtime_at(folder, max_concurrency=concurrency)
        try:
            latencies: list[float] = []
            gate = asyncio.Semaphore(concurrency)
            async with Watcher(rt.store, every=0.05) as watch:

                async def one() -> None:
                    async with gate:
                        t0 = time.monotonic()
                        run_id, sentinel, cid = await submit(rt, definition_fast())
                        await asyncio.wait_for(watch.expect(run_id), 120)
                        latencies.append(time.monotonic() - t0)

                t0 = time.monotonic()
                await asyncio.gather(*(one() for _ in range(flows)))
                total = time.monotonic() - t0
            latencies.sort()
            p95 = latencies[max(int(len(latencies) * 0.95) - 1, 0)] if latencies else float("inf")
            return {
                "flows": flows,
                "ok": len(latencies),
                "p50": round(statistics.median(latencies), 3) if latencies else None,
                "p95": round(p95, 3),
                "steps_per_s": round(3 * len(latencies) / total, 1),
            }
        finally:
            await rt.stop()


def worker_main(folder: str, submit_first: bool) -> None:
    async def go() -> None:
        rt = await runtime_at(folder, max_concurrency=10, lease_s=2.0)
        if submit_first:
            run_id, sentinel, cid = await submit(rt, definition_killed())
            print(
                json.dumps({"run_id": str(run_id), "sentinel": str(sentinel), "cid": cid}),
                flush=True,
            )
        await asyncio.sleep(3600)

    asyncio.run(go())


async def measure_kill() -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="loamz-gate-") as folder:
        me = [sys.executable, __file__, "--worker", folder]
        a = subprocess.Popen([*me, "--submit"], stdout=subprocess.PIPE, text=True)  # noqa: S603
        info = json.loads(a.stdout.readline())  # type: ignore[union-attr]
        run_id, sentinel = RunId(info["run_id"]), RunId(info["sentinel"])
        reader = runtime_store(folder)
        await reader.start()
        try:
            await asyncio.sleep(0.6)  # the slow step is running now
            a.send_signal(signal.SIGKILL)
            a.wait()
            killed = time.monotonic()
            b = subprocess.Popen(me)  # noqa: S603
            try:
                asked = await await_entry(reader, run_id, "workflow.approval.requested", 60)
                await reader.signal(run_id, "approval:ask", {"approved": True, "by": "user:ana"})
                out = await await_reply(reader, sentinel, info["cid"], 60)
            finally:
                b.kill()
            ok = bool(out and out["status"] == "succeeded" and asked)
            text = out["steps"]["last"]["result"]["text"] if ok else ""
            return {
                "resumed": ok,
                "answer": text,
                "seconds_after_kill": round(time.monotonic() - killed, 1),
            }
        finally:
            await reader.aclose()


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--waiting", type=int, default=200)
    parser.add_argument("--flows", type=int, default=200)
    parser.add_argument("--concurrency", type=int, default=20)
    parser.add_argument("--worker", help="internal: run a worker on this folder")
    parser.add_argument("--submit", action="store_true")
    args = parser.parse_args()
    if args.worker:
        worker_main(args.worker, args.submit)
        return 0
    results = {
        "waiting": asyncio.run(measure_waiting(args.waiting)),
        "speed": asyncio.run(measure_speed(args.flows, args.concurrency)),
        "kill": asyncio.run(measure_kill()),
    }
    w, s, k = results["waiting"], results["speed"], results["kill"]
    marks = {
        f"no slot held by {w['n']} waiting workflows": w["slots_held"] == 0
        and w["waiting"] == w["n"],
        "all of them finish when approved": w["finished"] == w["n"],
        f"p95 start to answer under 1.0 s at {args.concurrency} at once": s["ok"] == s["flows"]
        and s["p95"] < 1.0,
        "50 steps per second on one worker": s["steps_per_s"] >= 50,
        "a worker killed with SIGKILL mid-step: the workflow resumes and answers once": bool(
            k["resumed"]
        )
        and k["answer"].count("got:") == 2,
    }
    print(json.dumps(results, indent=2))
    for name, ok in marks.items():
        print(("PASS  " if ok else "FAIL  ") + name)
    return 0 if all(marks.values()) else 1


if __name__ == "__main__":
    os.environ.setdefault("PYTHONUNBUFFERED", "1")
    raise SystemExit(main())
