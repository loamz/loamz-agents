"""Best-effort turn traces through the workspace's governed MLflow endpoint."""

from __future__ import annotations

import asyncio
import re
from datetime import datetime
from typing import TYPE_CHECKING

import httpx
from opentelemetry.proto.collector.trace.v1.trace_service_pb2 import ExportTraceServiceRequest
from opentelemetry.proto.trace.v1.trace_pb2 import Span, Status

from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.types.auth import AsPrincipalToken, AsUser
from loamz.runtime.kernel.types.run_log import RunLogEntry, RunLogKind
from loamz.runtime.kernel.types.trace import TraceContext
from loamz.runtime.kernel.types.user import UserCtx

if TYPE_CHECKING:
    from loamz.runtime.kernel.types.run_status import RunId
    from loamz.server.agents.bootstrap.container import Container

_WORKSPACE = re.compile(r"[0-9a-f-]{8,64}")
_EXPERIMENT = re.compile(r"[a-zA-Z0-9_-]{1,120}")
_NAME = re.compile(r"[a-zA-Z0-9_./:-]{1,120}")
_TERMINAL = {RunLogKind.RUN_COMPLETED, RunLogKind.RUN_FAILED, RunLogKind.RUN_CANCELLED}
_MAX_CALLS = 256
_MAX_PENDING = 32
_CONTENT_LIMIT = 2048


def _timestamp(at: datetime) -> int:
    return int(at.timestamp() * 1_000_000_000)


def _attribute(span: Span, key: str, value: object) -> None:
    if isinstance(value, bool):
        span.attributes.add(key=key).value.bool_value = value
    elif isinstance(value, int) and 0 <= value < 2**63:
        span.attributes.add(key=key).value.int_value = value
    elif isinstance(value, str):
        span.attributes.add(key=key).value.string_value = value


class TurnTrace:
    """Keep only the fields allowed for export, even while a turn is running."""

    def __init__(self, *, content: bool) -> None:
        trace = TraceContext.new()
        self.trace_id = bytes.fromhex(trace.trace_id)
        self.root = Span(
            trace_id=self.trace_id, span_id=bytes.fromhex(trace.span_id), name="agent turn"
        )
        self.calls: list[Span] = []
        self.started: dict[str, int] = {}
        self.keep_content = content
        self.prompt = ""
        self.answer = ""

    def record(self, entry: RunLogEntry) -> bool:
        stamp = _timestamp(entry.ts)
        if not self.root.start_time_unix_nano:
            self.root.start_time_unix_nano = stamp
        data = entry.payload
        if entry.kind == RunLogKind.EFFECT_INTENT and len(self.started) < _MAX_CALLS:
            effect = data.get("effect_id")
            if isinstance(effect, str) and data.get("kind") in {"llm", "tool"}:
                self.started.setdefault(effect, stamp)
        elif entry.kind in {RunLogKind.LLM_CALL, RunLogKind.TOOL_RESULT}:
            self._call(entry, stamp)
        elif self.keep_content and entry.kind in {
            RunLogKind.USER_MESSAGE,
            RunLogKind.ASSISTANT_MESSAGE,
        }:
            value = data.get("text")
            if isinstance(value, str):
                if entry.kind == RunLogKind.USER_MESSAGE and not self.prompt:
                    self.prompt = value[:_CONTENT_LIMIT]
                elif entry.kind == RunLogKind.ASSISTANT_MESSAGE:
                    self.answer = value[:_CONTENT_LIMIT]
        if entry.kind in _TERMINAL:
            self.root.end_time_unix_nano = stamp
            self.root.status.code = (
                Status.STATUS_CODE_OK
                if entry.kind == RunLogKind.RUN_COMPLETED
                else Status.STATUS_CODE_ERROR
            )
            return True
        return False

    def _call(self, entry: RunLogEntry, stamp: int) -> None:
        if len(self.calls) >= _MAX_CALLS:
            return
        data = entry.payload
        effect = data.get("call_id")
        begin = self.started.pop(effect, stamp) if isinstance(effect, str) else stamp
        is_model = entry.kind == RunLogKind.LLM_CALL
        call = Span(
            trace_id=self.trace_id,
            span_id=bytes.fromhex(TraceContext.new().span_id),
            parent_span_id=self.root.span_id,
            name="model call" if is_model else "tool call",
            start_time_unix_nano=min(begin, stamp),
            end_time_unix_nano=stamp,
        )
        _attribute(call, "gen_ai.operation.name", "chat" if is_model else "execute_tool")
        name = data.get("model" if is_model else "tool_name")
        if isinstance(name, str) and _NAME.fullmatch(name):
            _attribute(call, "gen_ai.request.model" if is_model else "gen_ai.tool.name", name)
        if is_model:
            for source, dest in (
                ("input_tokens", "gen_ai.usage.input_tokens"),
                ("output_tokens", "gen_ai.usage.output_tokens"),
                ("tokens", "loamz.usage.total_tokens"),
            ):
                _attribute(call, dest, data.get(source))
        else:
            call.status.code = Status.STATUS_CODE_OK if data.get("ok") else Status.STATUS_CODE_ERROR
        self.calls.append(call)

    def body(self) -> bytes:
        if self.prompt:
            _attribute(self.root, "request_preview", self.prompt)
        if self.answer:
            _attribute(self.root, "response_preview", self.answer)
        request = ExportTraceServiceRequest()
        resource = request.resource_spans.add()
        resource.resource.attributes.add(key="service.name").value.string_value = "loamz-agents"
        group = resource.scope_spans.add()
        group.scope.name = "loamz.agents.turn"
        group.spans.extend([self.root, *self.calls])
        return request.SerializeToString()


class TraceExports:
    def __init__(
        self, container: Container, transport: httpx.AsyncBaseTransport | None = None
    ) -> None:
        self._c = container
        self._transport = transport
        self._tasks: set[asyncio.Task[None]] = set()

    def watch(self, caller: Caller, run_id: RunId, workspace: str) -> None:
        settings = self._c.settings.data
        experiment = settings.trace_experiments.get(workspace)
        if (
            not settings.url
            or not experiment
            or not _WORKSPACE.fullmatch(workspace)
            or not _EXPERIMENT.fullmatch(experiment)
            or len(self._tasks) >= _MAX_PENDING
        ):
            return
        task = asyncio.create_task(self._watch(caller, run_id, workspace, experiment))
        self._tasks.add(task)
        task.add_done_callback(self._tasks.discard)

    async def _watch(self, caller: Caller, run_id: RunId, workspace: str, experiment: str) -> None:
        try:
            async with asyncio.timeout(900):
                turn = TurnTrace(content=self._c.settings.data.trace_content)
                async for entry in self._c.runtime.tail(run_id):
                    if turn.record(entry):
                        await self._send(caller, workspace, experiment, turn.body())
                        return
        except Exception:
            # A failed broker or collector must not change the run or expose credentials.
            return

    async def _send(self, caller: Caller, workspace: str, experiment: str, body: bytes) -> None:
        data = self._c.settings.data
        auth = caller.auth or (AsUser(caller.token) if caller.token else None)
        if isinstance(auth, AsPrincipalToken) and auth.audience == data.audience:
            token = auth.token
        elif isinstance(auth, AsUser) and self._c.exchange_broker is not None:
            token = await self._c.exchange_broker.credential(
                UserCtx.of(caller.user_id, caller.tenant_id, groups=tuple(caller.groups)),
                auth,
                audience=data.audience,
                scopes=frozenset(),
                ttl_s=120,
            )
        else:
            return
        async with httpx.AsyncClient(
            transport=self._transport, follow_redirects=False, timeout=5
        ) as client:
            await client.post(
                f"{data.url.rstrip('/')}/api/v1/workspaces/{workspace}/mlflow/v1/traces",
                headers={
                    "Authorization": f"Bearer {token}",
                    "Content-Type": "application/x-protobuf",
                    "x-mlflow-experiment-id": experiment,
                },
                content=body,
            )

    async def close(self) -> None:
        tasks = tuple(self._tasks)
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)


def trace_exports(container: Container) -> TraceExports:
    exports = TraceExports(container)
    container.on_close(exports.close)
    return exports
