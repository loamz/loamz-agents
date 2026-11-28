from __future__ import annotations

from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.tools import ToolRisk
from loamz.server.agents.bootstrap import data_mcp


class Broker:
    async def credential(self, user, auth, *, audience, scopes, ttl_s):
        assert user.subject == "ana" and auth.token == "person" and audience == "loamz-data"
        return "exchanged"


async def test_data_tools_are_selected_mapped_and_writes_need_approval(monkeypatch):
    requests = []

    class Client:
        async def connect_http(self, url, headers):
            requests.append((url, headers))

        async def list_tools(self):
            return [
                {"name": name, "description": "", "inputSchema": {"type": "object"}}
                for name in ("list_catalog", "run_pipeline", "cat.schema.function", "hidden")
            ]

        async def disconnect(self):
            pass

    monkeypatch.setattr(data_mcp, "MCPClient", Client)
    caller = Caller(tenant_id="org", user_id="ana", token="person")
    found = await data_mcp.tools_for_data(
        "http://data",
        "loamz-data",
        Broker(),
        caller,
        "12345678",
        ["list_catalog", "run_pipeline", "cat.schema.function"],
    )
    assert [t.remote_name for t in found] == ["list_catalog", "run_pipeline", "cat.schema.function"]
    assert [t.risk for t in found] == [ToolRisk.SAFE, ToolRisk.HIGH, ToolRisk.HIGH]
    assert all("." not in t.name and len(t.name) <= 64 for t in found)
    assert len({t.name for t in found}) == 3
    assert requests == [
        ("http://data/api/v1/workspaces/12345678/mcp", {"Authorization": "Bearer exchanged"})
    ]
    denied = await found[0].execute(ctx=None)
    assert denied.is_error
    assert (
        await data_mcp.tools_for_data(
            "http://data",
            "loamz-data",
            Broker(),
            Caller("org", "ana"),
            "12345678",
            ["list_catalog"],
        )
        == []
    )
