from __future__ import annotations

import json

import httpx
import pytest

from loamz.runtime.kernel.runtime.cancellation import CancellationToken
from loamz.runtime.kernel.types.auth import AsUser
from loamz.runtime.kernel.types.content import ChatMessage, Role, TextBlock, ToolUseBlock
from loamz.runtime.kernel.types.run import RunMeta, RunScope
from loamz.runtime.providers.llm import loamz_data


class Broker:
    def __init__(self):
        self.calls = []

    async def credential(self, user, auth, *, audience, scopes, ttl_s):
        self.calls.append((user.subject, audience, auth.token))
        return "exchanged"


def context(workspace="aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee", auth=AsUser("person-token")):
    return RunMeta(
        run_id="test",
        cancellation=CancellationToken(),
        auth=auth,
        scope=RunScope(
            tenant_id="org", user_id="ana", attributes=(("loamz.data/workspace", workspace),)
        ),
    )


@pytest.mark.asyncio
async def test_gateway_uses_person_and_workspace_for_each_call(monkeypatch):
    seen = []

    def reply(req):
        payload = json.loads(req.content)
        seen.append(
            (req.url.path, req.headers["authorization"], payload["model"], payload.get("stream"))
        )
        if payload.get("stream"):
            data = 'data: {"id":"1","object":"chat.completion.chunk","created":1,"model":"m","choices":[{"index":0,"delta":{"content":"hello"},"finish_reason":null}]}\n\ndata: {"id":"1","object":"chat.completion.chunk","created":1,"model":"m","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
            return httpx.Response(200, text=data, headers={"content-type": "text/event-stream"})
        return httpx.Response(
            200,
            json={
                "id": "1",
                "object": "chat.completion",
                "created": 1,
                "model": "m",
                "choices": [
                    {
                        "index": 0,
                        "finish_reason": "tool_calls",
                        "message": {
                            "role": "assistant",
                            "content": None,
                            "tool_calls": [
                                {
                                    "id": "c",
                                    "type": "function",
                                    "function": {"name": "test", "arguments": "{}"},
                                }
                            ],
                        },
                    }
                ],
            },
        )

    original = loamz_data._GatewayClient

    class Client(original):
        def __init__(self, **kwargs):
            kwargs["http_client"] = httpx.AsyncClient(transport=httpx.MockTransport(reply))
            super().__init__(**kwargs)

    monkeypatch.setattr(loamz_data, "_GatewayClient", Client)
    broker = Broker()
    model = loamz_data.DataChatModel("my-endpoint", "http://data", broker, "loamz-data")
    messages = [ChatMessage(role=Role.USER, content=[TextBlock(text="private")])]
    result = await model.generate(messages, ctx=context())
    events = [event async for event in model.generate_stream(messages, ctx=context())]
    assert any(isinstance(block, ToolUseBlock) for block in result.content)
    assert any(getattr(event, "text", None) == "hello" for event in events)
    assert broker.calls == [("ana", "loamz-data", "person-token")] * 2
    assert all(
        path.endswith("/gateway/v1/chat/completions")
        and auth == "Bearer exchanged"
        and name == "my-endpoint"
        for path, auth, name, _ in seen
    )
    assert [entry[3] for entry in seen] == [None, True]
    assert "person-token" not in repr(model) and "exchanged" not in repr(model)


@pytest.mark.asyncio
async def test_gateway_refuses_background_and_missing_workspace():
    model = loamz_data.DataChatModel("endpoint", "http://data", Broker(), "loamz-data")
    with pytest.raises(RuntimeError, match="signed-in person"):
        await model.generate([], ctx=None)
    with pytest.raises(RuntimeError, match="workspace"):
        await model.generate([], ctx=context(workspace="invalid"))
    with pytest.raises(RuntimeError, match="signed-in person"):
        await model.generate([], ctx=context(auth=None))


@pytest.mark.asyncio
async def test_gateway_errors_do_not_echo_secrets_or_prompts(monkeypatch, caplog):
    original = loamz_data._GatewayClient

    class Client(original):
        def __init__(self, **kwargs):
            kwargs["http_client"] = httpx.AsyncClient(
                transport=httpx.MockTransport(
                    lambda request: httpx.Response(
                        400, json={"error": "person-token private-prompt exchanged"}
                    )
                )
            )
            super().__init__(**kwargs)

    monkeypatch.setattr(loamz_data, "_GatewayClient", Client)
    model = loamz_data.DataChatModel("endpoint", "http://data", Broker(), "loamz-data")
    messages = [ChatMessage(role=Role.USER, content=[TextBlock(text="private-prompt")])]
    with pytest.raises(RuntimeError) as error:
        await model.generate(messages, ctx=context())
    for secret in ("person-token", "private-prompt", "exchanged"):
        assert secret not in str(error.value)
        assert secret not in caplog.text
