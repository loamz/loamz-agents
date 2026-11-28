"""The durable interpreter of a workflow definition (`workflow_def`): one agent whose run is the workflow.

Everything it does goes through the run's journal (`ctx.ask`, `ctx.sleep_until`, `ctx.sleep_until_signal`), so a run that waits for a person for days costs
nothing while it waits, survives a restart or a lost worker, and is picked up by any worker where it left off. The definition and the parameters come in the
start message, so a replay always reads the version the run started with. Branch conditions and templates are the safe expression language, never code.

A run starts with a data message ``{"definition": {...}, "params": {...}}`` and replies ``{"status": "succeeded" | "failed", "steps": {id: {"status", "result", "error"}}}``.
An approval step waits for the signal ``approval:<step id>`` with ``{"approved": bool, "by": str, "comment": str}``: deciding who may send it is the product's job.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import timedelta
from functools import cached_property
from typing import Any

from loamz.runtime.kernel.agents.flows import _make_step_message, _text_from_outcome
from loamz.runtime.kernel.agents.routed import RoutedAgent, handle
from loamz.runtime.kernel.agents.workflow_def import Step, Workflow
from loamz.runtime.kernel.agents.workflow_expr import render, truthy
from loamz.runtime.kernel.runtime.context import RunContext
from loamz.runtime.kernel.runtime.message import DataPayload, Message
from loamz.runtime.kernel.runtime.scheduler import RunRetryPolicy
from loamz.runtime.kernel.types.identity import Actor

SUCCEEDED, FAILED, SKIPPED, REJECTED = "succeeded", "failed", "skipped", "rejected"
_BAD = frozenset({FAILED, REJECTED})


def _result(status: str, result: Any = None, error: str = "") -> dict[str, Any]:
    return {"status": status, "result": result, "error": error}


@dataclass
class WorkflowAgent(RoutedAgent):
    """Runs the workflow a start message carries. Register one under a name; any worker can then run or resume it."""

    name: str = "workflow"
    description: str = "Runs a workflow definition durably"

    @cached_property
    def id(self) -> Actor:
        return Actor(type="workflow", key=self.name)

    @handle(DataPayload)
    async def _on_start(self, ctx: RunContext, msg: Message) -> None:
        data = msg.payload.data if isinstance(msg.payload, DataPayload) else {}
        workflow = Workflow.model_validate(data.get("definition"))
        params = workflow.with_params(
            data.get("params") if isinstance(data.get("params"), dict) else None
        )
        results: dict[str, dict[str, Any]] = {}
        skipped_by_branch: set[str] = set()
        for level in workflow.levels():
            for step in level:
                scope = {"params": params, "steps": results}
                status = self._should_run(step, results, skipped_by_branch)
                if status is not None:
                    results[step.id] = _result(status)
                    continue
                await ctx.log_once("workflow.step.started", {"step": step.id, "kind": step.kind})
                results[step.id] = await self._run_step(ctx, step, scope, skipped_by_branch)
                await ctx.log_once(
                    "workflow.step.finished",
                    {"step": step.id, "status": results[step.id]["status"]},
                )
        failed = any(r["status"] in _BAD for r in results.values())
        await ctx.reply(msg, {"status": FAILED if failed else SUCCEEDED, "steps": results})

    @staticmethod
    def _should_run(
        step: Step, results: dict[str, dict[str, Any]], skipped_by_branch: set[str]
    ) -> str | None:
        """None to run the step, or the status it gets instead (skipped)."""
        if step.id in skipped_by_branch:
            return SKIPPED
        states = [results[d]["status"] for d in step.needs]
        if step.run_if == "all_done":
            return None
        if step.run_if == "any_failed":
            return None if any(s in _BAD for s in states) else SKIPPED
        return None if all(s == SUCCEEDED for s in states) else SKIPPED

    async def _run_step(
        self, ctx: RunContext, step: Step, scope: dict[str, Any], skipped_by_branch: set[str]
    ) -> dict[str, Any]:
        if step.kind == "set":
            return _result(SUCCEEDED, _value_of(step.value, scope))
        if step.kind == "branch":
            taken, other = (
                (step.then, step.otherwise)
                if truthy(step.when, scope)
                else (step.otherwise, step.then)
            )
            skipped_by_branch.update(other)
            return _result(
                SUCCEEDED,
                {"taken": "then" if taken is step.then else "otherwise", "steps": list(taken)},
            )
        if step.kind == "wait":
            await ctx.sleep_until(await ctx.now() + timedelta(seconds=step.seconds))
            return _result(SUCCEEDED)
        if step.kind == "approval":
            await ctx.log_once(
                "workflow.approval.requested", {"step": step.id, "approvers": step.approvers}
            )
            decision = await ctx.sleep_until_signal(f"approval:{step.id}")
            approved = bool(decision.get("approved"))
            return _result(
                SUCCEEDED if approved else REJECTED,
                {
                    "approved": approved,
                    "by": decision.get("by", ""),
                    "comment": decision.get("comment", ""),
                },
            )
        return await self._run_agent(ctx, step, scope)

    async def _run_agent(
        self, ctx: RunContext, step: Step, scope: dict[str, Any]
    ) -> dict[str, Any]:
        text = render(step.prompt, scope)
        target = Actor(type="agent", key=step.agent)
        error = ""
        for attempt in range(step.retry.max + 1):
            if attempt:
                await ctx.sleep_until(
                    await ctx.now() + timedelta(seconds=step.retry.backoff_s * (2 ** (attempt - 1)))
                )
            message = _make_step_message(target, text, sender=self.id)
            # The step's own retry setting is the only retry: the child is not re-run by the engine on top of it.
            child = await ctx.spawn(
                target, boot=message, retry_policy=RunRetryPolicy(max_retries=0)
            )
            outcome = await ctx.ask(child, message, timeout=step.timeout_s)
            if outcome.kind == "replied":
                return _result(SUCCEEDED, {"text": _text_from_outcome(outcome)})
            error = outcome.kind
        return _result(FAILED, error=error)


def _value_of(expr: Any, scope: dict[str, Any]) -> Any:
    from loamz.runtime.kernel.agents.workflow_expr import evaluate

    return evaluate(expr, scope)


__all__ = ["WorkflowAgent"]
