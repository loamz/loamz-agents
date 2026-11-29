"""The durable interpreter of a workflow definition (`workflow_def`): one agent whose run is the workflow.

Everything it does goes through the run's journal (`ctx.ask`, `ctx.sleep_until`, `ctx.sleep_until_signal`), so a run that waits for a person for days costs
nothing while it waits, survives a restart or a lost worker, and is picked up by any worker where it left off. The definition and the parameters come in the
start message, so a replay always reads the version the run started with. Branch conditions and templates are the safe expression language, never code.

A run starts with a data message ``{"definition": {...}, "params": {...}}`` and replies ``{"status": "succeeded" | "failed", "steps": {id: {"status", "result", "error"}}}``.
An approval step waits for the signal ``approval:<step id>`` with ``{"approved": bool, "by": str, "comment": str}``: deciding who may send it is the product's job.
"""

from __future__ import annotations

from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from datetime import timedelta
from functools import cached_property
from typing import Any, Protocol

from loamz.runtime.kernel.agents.routed import RoutedAgent, handle
from loamz.runtime.kernel.agents.workflow_def import Step, Workflow
from loamz.runtime.kernel.agents.workflow_expr import render, truthy
from loamz.runtime.kernel.runtime.context import RunContext
from loamz.runtime.kernel.runtime.message import DataPayload, Message
from loamz.runtime.kernel.runtime.scheduler import RunRetryPolicy
from loamz.runtime.kernel.types.content import JsonObject
from loamz.runtime.kernel.types.identity import Actor

STEP_TYPE = "wfstep"
"""The actor type of one execution of an agent step. A fresh actor per execution (`spawn_child` derives a unique address), so steps of
different workflows never queue behind each other in one mailbox; the host registers how to build it (`step_factory`)."""
StepExecutor = Callable[[RunContext, str, str, dict[str, Any]], Awaitable[dict[str, Any]]]
"""What the host does for an agent step: `(ctx, agent id, prompt, context) -> {"text": ...}` (any JSON object). `context` is what the host put in the start
message (who owns the workflow, which tenant). It acts with the run's own authority (`ctx.auth`)."""


class PipelineExecutor(Protocol):
    async def start(
        self, ctx: RunContext, pipeline: str, params: JsonObject, context: JsonObject
    ) -> JsonObject: ...

    async def poll(
        self, ctx: RunContext, pipeline: str, run_id: str, context: JsonObject
    ) -> JsonObject: ...


POLL_S = 3


async def _pipeline(
    ctx: RunContext,
    executor: PipelineExecutor,
    pipeline: str,
    params: JsonObject,
    context: JsonObject,
    timeout_s: float,
) -> JsonObject:
    deadline = await ctx.now() + timedelta(seconds=timeout_s)

    async def wait() -> bool:
        now = await ctx.now()
        if now >= deadline:
            return False
        await ctx.sleep_until(min(deadline, now + timedelta(seconds=POLL_S)))
        return await ctx.now() < deadline

    async def start() -> JsonObject:
        return await executor.start(ctx, pipeline, params, context)

    while True:
        if context.get("require_authority"):
            ctx.require_authority()
        started = await ctx.external_effect(
            "workflow.pipeline.start", {"pipeline": pipeline}, start
        )
        if started.get("state") != "starting":
            break
        if not await wait():
            return {"error": "Pipeline did not become ready"}
    if "error" in started:
        return started
    run_id = str(started["run_id"])

    async def poll() -> JsonObject:
        if context.get("require_authority"):
            ctx.require_authority()
        return await executor.poll(ctx, pipeline, run_id, context)

    while True:
        result = await ctx.external_effect(
            "workflow.pipeline.poll", {"run_id": run_id}, poll, idempotent=True
        )
        if "error" in result or result.get("state") == "success":
            return result
        if result.get("state") == "failed":
            return {**result, "error": "Pipeline failed", "retryable": True}
        if not await wait():
            return {"error": "Pipeline did not finish before the step timed out"}


SUCCEEDED, FAILED, SKIPPED, REJECTED = "succeeded", "failed", "skipped", "rejected"
_BAD = frozenset({FAILED, REJECTED})


def _result(status: str, result: Any = None, error: str = "") -> dict[str, Any]:
    return {"status": status, "result": result, "error": error}


@dataclass
class WorkflowStepAgent(RoutedAgent):
    """One execution of an agent step: asks the host's executor and replies with what it answers."""

    executor: StepExecutor
    pipeline_executor: PipelineExecutor | None = None
    key: str = ""
    name: str = "workflow-step"

    @cached_property
    def id(self) -> Actor:
        return Actor(type=STEP_TYPE, key=self.key)

    @handle(DataPayload)
    async def _on_step(self, ctx: RunContext, msg: Message) -> None:
        data = msg.payload.data if isinstance(msg.payload, DataPayload) else {}
        context = data.get("context") if isinstance(data.get("context"), dict) else {}
        if data.get("kind") == "pipeline":
            executor = self.pipeline_executor
            params = data.get("params")
            result = (
                await _pipeline(
                    ctx,
                    executor,
                    str(data["pipeline"]),
                    dict(params) if isinstance(params, dict) else {},
                    dict(context),
                    float(data["timeout_s"]),
                )
                if executor is not None
                else {"error": "Pipeline steps are unavailable"}
            )
            await ctx.reply(msg, result)
            return
        if context.get("require_authority"):
            ctx.require_authority()
        await ctx.reply(
            msg,
            await self.executor(
                ctx, str(data.get("agent", "")), str(data.get("prompt", "")), dict(context)
            ),
        )


def step_factory(
    executor: StepExecutor, pipeline_executor: PipelineExecutor | None = None
) -> Callable[[Actor], WorkflowStepAgent]:
    """For `runtime.register_factory(STEP_TYPE, step_factory(executor))`: any worker can then run, or resume, a step."""
    return lambda actor: WorkflowStepAgent(
        executor=executor, pipeline_executor=pipeline_executor, key=actor.key
    )


def workflow_factory(actor: Actor) -> WorkflowAgent:
    """For `runtime.register_factory("workflow", workflow_factory)`: any worker can run or resume any workflow run."""
    return WorkflowAgent(name=actor.key)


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
        context = data.get("context") if isinstance(data.get("context"), dict) else {}
        results: dict[str, dict[str, Any]] = {}
        skipped_by_branch: set[str] = set()
        for level in workflow.levels():
            for step in level:
                scope = {"params": params, "steps": results}
                status = self._should_run(step, results, skipped_by_branch)
                if status is not None:
                    results[step.id] = _result(status)
                    await ctx.log_once(
                        "workflow.step.finished", {"step": step.id, **_brief(results[step.id])}
                    )
                    continue
                await ctx.log_once("workflow.step.started", {"step": step.id, "kind": step.kind})
                results[step.id] = await self._run_step(
                    ctx, step, scope, skipped_by_branch, context
                )
                await ctx.log_once(
                    "workflow.step.finished", {"step": step.id, **_brief(results[step.id])}
                )
        failed = any(r["status"] in _BAD for r in results.values())
        final = {"status": FAILED if failed else SUCCEEDED, "steps": results}
        await ctx.log_once(
            "workflow.result",
            {"status": final["status"], "steps": {k: _brief(v) for k, v in results.items()}},
        )
        await ctx.reply(msg, final)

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
        self,
        ctx: RunContext,
        step: Step,
        scope: dict[str, Any],
        skipped_by_branch: set[str],
        context: dict[str, Any],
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
            await ctx.log_once(
                "workflow.approval.decided",
                {
                    "step": step.id,
                    "approved": approved,
                    "by": str(decision.get("by", "")),
                    "comment": str(decision.get("comment", ""))[:500],
                },
            )
            return _result(
                SUCCEEDED if approved else REJECTED,
                {
                    "approved": approved,
                    "by": decision.get("by", ""),
                    "comment": decision.get("comment", ""),
                },
            )
        return await self._run_external(ctx, step, scope, context)

    async def _run_external(
        self, ctx: RunContext, step: Step, scope: dict[str, Any], context: dict[str, Any]
    ) -> dict[str, Any]:
        if context.get("require_authority"):
            ctx.require_authority()
        text = render(step.prompt, scope)
        error = ""
        for attempt in range(step.retry.max + 1):
            if attempt:
                await ctx.sleep_until(
                    await ctx.now() + timedelta(seconds=step.retry.backoff_s * (2 ** (attempt - 1)))
                )
            message = Message(
                target=Actor(type=STEP_TYPE, key=""),
                sender=self.id,
                payload=DataPayload(
                    data={
                        "kind": step.kind,
                        "pipeline": step.pipeline,
                        "params": _render_params(step.params, scope),
                        "timeout_s": step.timeout_s,
                        "agent": step.agent,
                        "prompt": text,
                        "run_as": step.run_as,
                        "context": context,
                    }
                ),
            )
            # The step's own retry setting is the only retry: the child is not re-run by the engine on top of it.
            child = await ctx.spawn_child(
                STEP_TYPE, boot=message, retry_policy=RunRetryPolicy(max_retries=0)
            )
            outcome = await ctx.ask(child, message, timeout=step.timeout_s)
            if (
                outcome.kind == "replied"
                and outcome.result is not None
                and isinstance(outcome.result.output, DataPayload)
            ):
                result = dict(outcome.result.output.data)
                if step.kind != "pipeline" or "error" not in result:
                    return _result(SUCCEEDED, result)
                error = str(result["error"])
                if result.get("retryable") is True:
                    continue
                break
            error = outcome.kind
            if step.kind == "pipeline":
                # Lost replies or timeouts can hide an accepted POST. Never start another in doubt.
                await ctx.cancel(child, reason="pipeline step stopped waiting")
                error = "Pipeline step could not confirm its outcome"
                break
        return _result(FAILED, error=error)


def _render_params(params: JsonObject, scope: JsonObject) -> JsonObject:
    return {
        key: render(value, scope) if isinstance(value, str) else value
        for key, value in params.items()
    }


def _brief(result: dict[str, Any]) -> dict[str, Any]:
    """A step's outcome as the run's record keeps it: the status, the error, and the result cut to a size a journal should hold."""
    import json

    text = json.dumps(result.get("result"), default=str)
    return {
        "status": result["status"],
        "error": str(result.get("error", ""))[:500],
        "result": result.get("result") if len(text) <= 4000 else {"truncated": text[:4000]},
    }


def _value_of(expr: Any, scope: dict[str, Any]) -> Any:
    from loamz.runtime.kernel.agents.workflow_expr import evaluate

    return evaluate(expr, scope)


__all__ = [
    "STEP_TYPE",
    "StepExecutor",
    "PipelineExecutor",
    "WorkflowAgent",
    "WorkflowStepAgent",
    "step_factory",
    "workflow_factory",
]
