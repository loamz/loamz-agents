"""Discover Data tools for one person and workspace; calls retain the run's own authority."""

from __future__ import annotations

import hashlib
import re

from loamz.runtime.auth.types import AsUser
from loamz.runtime.data.source import ONLY_HEADER, only_of
from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.types.run import scope_of
from loamz.runtime.kernel.types.user import UserCtx
from loamz.runtime.toolkit.mcp.client import MCPClient
from loamz.runtime.toolkit.mcp.product import ManifestTool, ProductEndpoint, ProductTool

_SAFE = frozenset({"list_catalog", "sql_query", "knowledge_search"})


class DataTool(ProductTool):
    def __init__(self, endpoint, tool, broker, workspace: str):
        super().__init__(endpoint, tool, broker)
        self._workspace = workspace

    def headers_for(self, user: UserCtx, token: str) -> dict[str, str]:
        only = only_of(user)
        base = super().headers_for(user, token)
        return base if only is None else {**base, ONLY_HEADER: ",".join(only)}

    async def execute(self, *, ctx: object = None, **kwargs: object):
        user = scope_of(ctx).user
        if user is None or user.attribute("loamz.data/workspace") != self._workspace:
            return self._failed(
                str(kwargs.get("call_id", "")), "Data tool needs its own workspace."
            )
        return await super().execute(ctx=ctx, **kwargs)


def tool_name(remote: str) -> str:
    """A stable, collision-resistant name accepted by model tool APIs."""
    stem = re.sub(r"[^a-zA-Z0-9_-]", "_", remote)[:37]
    return f"data__{stem}_{hashlib.sha256(remote.encode()).hexdigest()[:16]}"


async def tools_for_data(
    url: str, audience: str, broker, caller: Caller, workspace: str, allowed: list[str] | None
) -> list[ProductTool]:
    if caller.kind != "user" or not caller.token or allowed == []:
        return []
    if allowed is not None and not any(
        name.startswith("data__") or name in _SAFE or name == "run_pipeline" or "." in name
        for name in allowed
    ):
        return []
    user = UserCtx.of(caller.user_id, caller.tenant_id, groups=tuple(caller.groups))
    endpoint = ProductEndpoint(
        id="data",
        audience=audience,
        mcp_url=f"{url.rstrip('/')}/api/v1/workspaces/{workspace}/mcp",
        manifest_url="",
        safe_tools=_SAFE,
    )
    client = MCPClient()
    try:
        token = await broker.credential(
            user, AsUser(caller.token), audience=audience, scopes=frozenset(), ttl_s=120
        )
        await client.connect_http(endpoint.mcp_url, headers={"Authorization": f"Bearer {token}"})
        found = await client.list_tools()
        tools = []
        for remote in found:
            name = str(remote["name"])
            safe_name = tool_name(name)
            if allowed is not None and safe_name not in allowed and name not in allowed:
                continue
            item = ManifestTool(
                name,
                str(remote["description"]),
                dict(remote["inputSchema"]),
                "read" if name in _SAFE else "write",
            )
            tool = DataTool(endpoint, item, broker, workspace)
            tool.name = safe_name
            tools.append(tool)
        return tools
    except Exception:
        raise RuntimeError("Could not connect to Data tools.") from None
    finally:
        await client.disconnect()
