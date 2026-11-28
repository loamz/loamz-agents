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
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from loamz.runtime.kernel.agents import WorkflowAgent
from loamz.runtime.kernel.runtime import ChatPayload, DataPayload, Message, RunContext
from loamz.runtime.kernel.runtime.runtime import Runtime
from loamz.runtime.kernel.types.content import content_blocks_to_str
from loamz.runtime.kernel.types.identity import Actor
from loamz.runtime.kernel.types.run_status import RunId, new_run_id
from loamz.runtime.stores.store import AgentStore
from loamz.runtime.testing.runtime import runtime_store


@dataclass
class Echo:
    name: str = "echo"
    delay: float = 0.0

    @property
    def id(self) -> Actor:
        return Actor(type="agent", key=self.name)

    async def run(self, ctx: RunContext, inbox: list[Message]) -> None:
        for msg in inbox:
            if self.delay:
                await asyncio.sleep(self.delay)
            text = (
                content_blocks_to_str(msg.payload.message.content)
                if isinstance(msg.payload, ChatPayload)
                else ""
            )
            await ctx.reply(msg, {"text": f"got: {text}"})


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
    agent = WorkflowAgent()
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


def rss_mb() -> float:
    for line in Path("/proc/self/status").read_text().splitlines():
        if line.startswith("VmRSS:"):
            return int(line.split()[1]) / 1024
    return 0.0


async def runtime_at(folder: str, **options: Any) -> Runtime:
    rt = Runtime(AgentStore.at(Path(folder) / "agents.db"), owns_store=True, **options)
    await rt.start()
    await rt.register(WorkflowAgent())
    await rt.register(Echo())
    return rt


async def measure_waiting(n: int) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="loamz-gate-") as folder:
        rt = await runtime_at(folder, max_concurrency=10)
        try:
            before = rss_mb()
            started = [await submit(rt, definition_wait()) for _ in range(n)]
            ready = await asyncio.gather(
                *(
                    await_entry(rt.store, r, "workflow.approval.requested", 120)
                    for r, _, _ in started
                )
            )
            await asyncio.sleep(0.5)
            held = len(rt._worker._tasks)  # noqa: SLF001 - the point is to count them
            memory = rss_mb() - before
            for r, _, _ in started:
                await rt.store.signal(r, "approval:ask", {"approved": True, "by": "user:ana"})
            replies = await asyncio.gather(
                *(await_reply(rt.store, s, c, 120) for _, s, c in started)
            )
            done = sum(1 for x in replies if x and x["status"] == "succeeded")
            return {
                "waiting": sum(ready),
                "slots_held": held,
                "memory_mb": round(memory, 1),
                "finished": done,
                "n": n,
            }
        finally:
            await rt.stop()


async def measure_speed(flows: int, concurrency: int) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="loamz-gate-") as folder:
        rt = await runtime_at(folder, max_concurrency=concurrency)
        try:
            latencies: list[float] = []
            gate = asyncio.Semaphore(concurrency)

            async def one() -> None:
                async with gate:
                    t0 = time.monotonic()
                    _, sentinel, cid = await submit(rt, definition_fast())
                    out = await await_reply(rt.store, sentinel, cid, 60)
                    if out and out["status"] == "succeeded":
                        latencies.append(time.monotonic() - t0)

            t0 = time.monotonic()
            await asyncio.gather(*(one() for _ in range(flows)))
            total = time.monotonic() - t0
            latencies.sort()
            p95 = latencies[int(len(latencies) * 0.95) - 1] if latencies else float("inf")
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
        await rt.register(Echo(name="slow", delay=1.5))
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
