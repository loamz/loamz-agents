"""Workflows: the safe expression language, the definition, and the durable interpreter."""

from __future__ import annotations

import asyncio
from dataclasses import dataclass, field
from typing import Any

import pytest

from loamz.runtime.kernel.agents import Workflow, WorkflowAgent
from loamz.runtime.kernel.agents.workflow_expr import (
    ExpressionError,
    evaluate,
    render,
    truthy,
    validate,
)
from loamz.runtime.kernel.runtime import ChatPayload, DataPayload, Message, RunContext
from loamz.runtime.kernel.types.content import content_blocks_to_str
from loamz.runtime.kernel.types.identity import Actor
from loamz.runtime.kernel.types.run_status import new_run_id
from loamz.runtime.testing.runtime import ephemeral_runtime

# ── the expression language ─────────────────────────────────────────────────

SCOPE = {
    "params": {"n": 7, "tags": ["a", "b"], "who": "ana"},
    "steps": {"q": {"status": "succeeded", "result": {"rows": 3}}},
}


def test_expressions_are_data_never_code():
    assert evaluate({"op": "gt", "args": [{"ref": "params.n"}, 5]}, SCOPE) is True
    assert truthy(
        {
            "op": "and",
            "args": [
                {"op": "eq", "args": [{"ref": "steps.q.result.rows"}, 3]},
                {"op": "in", "args": ["a", {"ref": "params.tags"}]},
            ],
        },
        SCOPE,
    )
    assert (
        evaluate({"ref": "steps.nothing.result.x"}, SCOPE) is None
    )  # a missing path is None, not an error
    assert (
        evaluate({"op": "gt", "args": [{"ref": "steps.nothing.result.x"}, 1]}, SCOPE) is False
    )  # and never orders
    assert evaluate({"op": "exists", "args": [{"ref": "params.who"}]}, SCOPE) is True
    for bad in (
        {"op": "system", "args": ["ls"]},
        {"ref": "__import__('os')"},
        {"ref": "params.a.b.c.d.e.f.g.h.i"},
        {"op": "eq", "args": [1]},
        {"call": "x"},
        [1, 2],
    ):
        with pytest.raises(ExpressionError):
            validate(bad)
    deep: Any = 1
    for _ in range(12):
        deep = {"op": "not", "args": [deep]}
    with pytest.raises(ExpressionError):
        validate(deep)


def test_templates_fill_only_paths_in_the_scope():
    assert (
        render(
            "{{params.who}} has {{steps.q.result.rows}} rows, {{params.none}}.{{os.environ}}", SCOPE
        )
        == "ana has 3 rows, ."
    )
    assert len(render("{{params.big}}", {"params": {"big": "x" * 9000}})) == 4000


# ── the definition ──────────────────────────────────────────────────────────


def _wf(*steps: dict[str, Any], params: dict[str, Any] | None = None) -> dict[str, Any]:
    return {"name": "w", "params": params or {}, "steps": list(steps)}


def test_a_definition_is_checked_when_it_is_saved():
    ok = Workflow.model_validate(
        _wf(
            {"id": "a", "kind": "set", "value": 1},
            {"id": "b", "kind": "set", "value": 2, "needs": ["a"]},
        )
    )
    assert [[s.id for s in level] for level in ok.levels()] == [["a"], ["b"]]
    for bad in (
        _wf({"id": "a", "kind": "set", "needs": ["a"]}),  # needs itself
        _wf(
            {"id": "a", "kind": "set", "needs": ["b"]}, {"id": "b", "kind": "set", "needs": ["a"]}
        ),  # a circle
        _wf({"id": "a", "kind": "set"}, {"id": "a", "kind": "set"}),  # duplicate ids
        _wf({"id": "Bad Id", "kind": "set"}),
        _wf({"id": "a", "kind": "agent"}),  # an agent step names its agent
        _wf({"id": "a", "kind": "approval"}),  # an approval names who may approve
        _wf(
            {"id": "a", "kind": "branch", "when": {"op": "eval", "args": ["x"]}, "then": ["b"]},
            {"id": "b", "kind": "set", "needs": ["a"]},
        ),
        _wf(
            {"id": "a", "kind": "branch", "when": True, "then": ["b"]}, {"id": "b", "kind": "set"}
        ),  # a branch target must need the branch
        _wf({"id": "a", "kind": "wait", "seconds": -1}),
    ):
        with pytest.raises(ValueError):
            Workflow.model_validate(bad)
    with pytest.raises(ValueError):
        Workflow.model_validate(_wf(*({"id": f"s{i}", "kind": "set"} for i in range(51))))
    assert ok.with_params({"unknown": 1}) == {}  # only declared parameters can be set


# ── the interpreter ─────────────────────────────────────────────────────────


@dataclass
class EchoBack:
    """Replies with what it was asked, prefixed."""

    name: str = "echo"
    prefix: str = "got: "

    @property
    def id(self) -> Actor:
        return Actor(type="agent", key=self.name)

    async def run(self, ctx: RunContext, inbox: list[Message]) -> None:
        for msg in inbox:
            text = (
                content_blocks_to_str(msg.payload.message.content)
                if isinstance(msg.payload, ChatPayload)
                else ""
            )
            await ctx.reply(msg, {"text": f"{self.prefix}{text}"})


@dataclass
class Flaky:
    """Fails its first `fails` messages, then answers."""

    fails: int
    name: str = "flaky"
    seen: list[int] = field(default_factory=list)

    @property
    def id(self) -> Actor:
        return Actor(type="agent", key=self.name)

    async def run(self, ctx: RunContext, inbox: list[Message]) -> None:
        for msg in inbox:
            self.seen.append(len(self.seen))
            if len(self.seen) <= self.fails:
                raise RuntimeError("not yet")
            await ctx.reply(msg, {"text": "finally"})


async def _start(rt, definition: dict[str, Any], params: dict[str, Any] | None = None):
    sentinel = new_run_id()
    agent = WorkflowAgent()
    msg = Message(
        target=agent.id,
        sender=Actor.user(),
        payload=DataPayload(data={"definition": definition, "params": params or {}}),
        reply_to=sentinel,
    )
    await rt.register(agent)
    run_id = await rt.submit(agent.id, msg)
    return run_id, sentinel, msg.correlation_id


async def _reply(rt, sentinel, cid, timeout: float = 8.0) -> dict[str, Any]:
    end = asyncio.get_event_loop().time() + timeout
    while asyncio.get_event_loop().time() < end:
        payload = await rt.store.consume(sentinel, f"reply:{cid}", f"test-wait:{sentinel}:{cid}")
        if payload is not None:
            return dict(payload)
        await asyncio.sleep(0.02)
    raise TimeoutError("the workflow did not finish")


async def _entries(rt, run_id, kind: str, timeout: float = 5.0):
    end = asyncio.get_event_loop().time() + timeout
    while asyncio.get_event_loop().time() < end:
        found = [e for e in await rt.read(run_id) if e.kind == kind]
        if found:
            return found
        await asyncio.sleep(0.02)
    raise TimeoutError(f"no {kind} entry")


async def test_steps_run_in_order_and_pass_results_by_template():
    definition = _wf(
        {"id": "first", "kind": "agent", "agent": "echo", "prompt": "hello {{params.who}}"},
        {
            "id": "second",
            "kind": "agent",
            "agent": "echo",
            "prompt": "then {{steps.first.result.text}}",
            "needs": ["first"],
        },
        params={"who": "ana"},
    )
    async with ephemeral_runtime() as rt:
        await rt.register(EchoBack())
        _, sentinel, cid = await _start(rt, definition, {"who": "bob"})
        out = await _reply(rt, sentinel, cid)
    assert out["status"] == "succeeded"
    assert out["steps"]["second"]["result"]["text"] == "got: then got: hello bob"


async def test_a_branch_runs_one_side_and_skips_the_other_and_what_needs_it():
    definition = _wf(
        {"id": "n", "kind": "set", "value": {"ref": "params.n"}},
        {
            "id": "pick",
            "kind": "branch",
            "needs": ["n"],
            "when": {"op": "gt", "args": [{"ref": "steps.n.result"}, 5]},
            "then": ["big"],
            "otherwise": ["small"],
        },
        {"id": "big", "kind": "set", "needs": ["pick"], "value": "big"},
        {"id": "small", "kind": "set", "needs": ["pick"], "value": "small"},
        {"id": "after", "kind": "set", "needs": ["small"], "value": "after small"},
        {
            "id": "always",
            "kind": "set",
            "needs": ["big", "small"],
            "run_if": "all_done",
            "value": "done",
        },
        params={"n": 1},
    )
    async with ephemeral_runtime() as rt:
        _, sentinel, cid = await _start(rt, definition, {"n": 9})
        out = await _reply(rt, sentinel, cid)
    steps = {k: v["status"] for k, v in out["steps"].items()}
    assert steps == {
        "n": "succeeded",
        "pick": "succeeded",
        "big": "succeeded",
        "small": "skipped",
        "after": "skipped",
        "always": "succeeded",
    }
    assert out["status"] == "succeeded"


async def test_a_failed_step_fails_the_workflow_but_a_handler_still_runs():
    definition = _wf(
        {"id": "boom", "kind": "agent", "agent": "flaky", "prompt": "x"},
        {"id": "ok", "kind": "set", "needs": ["boom"], "value": 1},
        {
            "id": "cleanup",
            "kind": "set",
            "needs": ["boom"],
            "run_if": "any_failed",
            "value": "cleaned",
        },
    )
    async with ephemeral_runtime() as rt:
        await rt.register(Flaky(fails=99))
        _, sentinel, cid = await _start(rt, definition)
        out = await _reply(rt, sentinel, cid)
    assert out["status"] == "failed"
    assert {k: v["status"] for k, v in out["steps"].items()} == {
        "boom": "failed",
        "ok": "skipped",
        "cleanup": "succeeded",
    }


async def test_a_step_is_retried_with_its_own_backoff():
    definition = _wf(
        {
            "id": "try",
            "kind": "agent",
            "agent": "flaky",
            "prompt": "x",
            "retry": {"max": 2, "backoff_s": 0},
        }
    )
    agent = Flaky(fails=2)
    async with ephemeral_runtime() as rt:
        await rt.register(agent)
        _, sentinel, cid = await _start(rt, definition)
        out = await _reply(rt, sentinel, cid)
    assert out["status"] == "succeeded" and out["steps"]["try"]["result"]["text"] == "finally"
    assert len(agent.seen) == 3


async def test_an_approval_waits_and_a_rejection_stops_what_needs_it():
    definition = _wf(
        {"id": "ask", "kind": "approval", "approvers": ["user:ana"]},
        {"id": "go", "kind": "set", "needs": ["ask"], "value": "went"},
    )
    async with ephemeral_runtime() as rt:
        run_id, sentinel, cid = await _start(rt, definition)
        await _entries(rt, run_id, "workflow.approval.requested")
        # While it waits for a person nothing is running and nothing has answered.
        assert await rt.store.consume(sentinel, f"reply:{cid}", "peek") is None
        await rt.store.signal(
            run_id, "approval:ask", {"approved": False, "by": "user:ana", "comment": "no"}
        )
        out = await _reply(rt, sentinel, cid)
        approved_id, sentinel2, cid2 = await _start(rt, definition)
        await _entries(rt, approved_id, "workflow.approval.requested")
        await rt.store.signal(approved_id, "approval:ask", {"approved": True, "by": "user:ana"})
        yes = await _reply(rt, sentinel2, cid2)
    assert (
        out["status"] == "failed"
        and out["steps"]["ask"]["status"] == "rejected"
        and out["steps"]["go"]["status"] == "skipped"
    )
    assert (
        yes["status"] == "succeeded"
        and yes["steps"]["ask"]["result"]["by"] == "user:ana"
        and yes["steps"]["go"]["result"] == "went"
    )
