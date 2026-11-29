import asyncio
from datetime import UTC, datetime, timedelta
from types import SimpleNamespace

import httpx
import pytest
from opentelemetry.proto.collector.trace.v1.trace_service_pb2 import ExportTraceServiceRequest

from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.types.auth import AsPrincipalToken, AsUser
from loamz.runtime.kernel.types.run_log import RunLogEntry, RunLogKind
from loamz.runtime.kernel.types.run_status import RunId
from loamz.server.agents.bootstrap.settings import DataSettings
from loamz.server.agents.features.conversations.chat.traces import TraceExports


@pytest.mark.parametrize(
    ("content", "principal", "status"), [(False, False, 200), (True, True, 503)]
)
async def test_turn_trace_routes_to_workspace_and_redacts_by_default(content, principal, status):
    sent = asyncio.Event()
    captures = []
    now = datetime.now(UTC)
    run_id = RunId("fixture-run")

    class Broker:
        async def credential(self, user, auth, **kwargs):
            assert user.tenant == "org" and user.subject == "owner"
            assert isinstance(auth, AsUser) and auth.token == "user-fixture"
            assert kwargs["audience"] == "loamz-data"
            return "exchanged-fixture"

    class Runtime:
        async def tail(self, rid):
            assert rid == run_id
            items = [
                (RunLogKind.USER_MESSAGE, {"text": "prompt fixture"}),
                (RunLogKind.EFFECT_INTENT, {"kind": "llm", "effect_id": "model"}),
                (
                    RunLogKind.LLM_CALL,
                    {
                        "call_id": "model",
                        "model": "model-fixture",
                        "input_tokens": 8,
                        "output_tokens": 5,
                        "tokens": 13,
                    },
                ),
                (RunLogKind.EFFECT_INTENT, {"kind": "tool", "effect_id": "tool"}),
                (
                    RunLogKind.TOOL_RESULT,
                    {"call_id": "tool", "tool_name": "lookup", "output": "tool data", "ok": True},
                ),
                (
                    RunLogKind.ASSISTANT_MESSAGE,
                    {"text": "answer fixture", "reasoning": "reasoning fixture"},
                ),
                (RunLogKind.RUN_COMPLETED, {}),
            ]
            for seq, (kind, payload) in enumerate(items):
                yield RunLogEntry(
                    run_id=rid, seq=seq, kind=kind, payload=payload, ts=now + timedelta(seconds=seq)
                )

    def data(request):
        expected_token = "principal-fixture" if principal else "exchanged-fixture"
        captures.append(
            (request, ExportTraceServiceRequest.FromString(request.content), expected_token)
        )
        sent.set()
        return httpx.Response(status)

    settings = DataSettings(
        url="https://data.test",
        trace_experiments={"abcd1234": "experiment-1"},
        trace_content=content,
    )
    host = SimpleNamespace(
        settings=SimpleNamespace(data=settings), runtime=Runtime(), exchange_broker=Broker()
    )
    exporter = TraceExports(host, httpx.MockTransport(data))
    caller = Caller(
        tenant_id="org",
        user_id="owner",
        token="user-fixture",
        auth=AsPrincipalToken("principal-fixture", "loamz-data") if principal else None,
    )
    exporter.watch(caller, run_id, "unconfigured")
    exporter.watch(caller, run_id, "abcd1234")
    await asyncio.wait_for(sent.wait(), 2)
    await exporter.close()

    [(request, decoded, token)] = captures
    assert request.url.path == "/api/v1/workspaces/abcd1234/mlflow/v1/traces"
    assert request.headers["x-mlflow-experiment-id"] == "experiment-1"
    assert request.headers["authorization"] == f"Bearer {token}"
    assert request.headers["content-type"] == "application/x-protobuf"
    root, model, tool = decoded.resource_spans[0].scope_spans[0].spans
    assert (model.name, tool.name) == ("model call", "tool call")
    assert model.parent_span_id == tool.parent_span_id == root.span_id
    assert model.end_time_unix_nano > model.start_time_unix_nano
    assert {a.key: a.value.int_value for a in model.attributes}["gen_ai.usage.output_tokens"] == 5
    previews = {a.key: a.value.string_value for a in root.attributes}
    assert previews == (
        {"request_preview": "prompt fixture", "response_preview": "answer fixture"}
        if content
        else {}
    )
    assert b"tool data" not in request.content and b"reasoning fixture" not in request.content


def test_turn_exports_are_off_by_default():
    assert not DataSettings().trace_experiments
    assert not DataSettings().trace_content
