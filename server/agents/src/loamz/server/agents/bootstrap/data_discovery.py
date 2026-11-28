"""The caller's available models and tools in a Data workspace."""

from __future__ import annotations

import re

import httpx

from loamz.engine.errors import NotFoundError, ServiceUnavailableError
from loamz.runtime.auth.types import AsUser
from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.types.user import UserCtx
from loamz.server.agents.bootstrap.container import Container
from loamz.server.agents.bootstrap.data_mcp import tools_for_data


def _settings(container: Container, caller: Caller, workspace: str):
    if not re.fullmatch(r"[0-9a-f-]{8,64}", workspace):
        raise NotFoundError("Data workspace not found.")
    if caller.kind != "user" or not caller.token:
        raise NotFoundError("Data workspace not found.")
    if not container.settings.data.url or container.exchange_broker is None:
        raise ServiceUnavailableError("Data is not configured.")
    return container.settings.data, container.exchange_broker


async def models(container: Container, caller: Caller, workspace: str) -> list[str]:
    data, broker = _settings(container, caller, workspace)
    user = UserCtx.of(caller.user_id, caller.tenant_id, groups=tuple(caller.groups))
    try:
        token = await broker.credential(
            user, AsUser(caller.token), audience=data.audience, scopes=frozenset(), ttl_s=120
        )
        async with httpx.AsyncClient(timeout=10, follow_redirects=False) as client:
            response = await client.get(
                f"{data.url.rstrip('/')}/api/v1/workspaces/{workspace}/gateway/v1/models",
                headers={"Authorization": f"Bearer {token}"},
            )
        if response.status_code == 404:
            raise NotFoundError("Data workspace not found.")
        response.raise_for_status()
        return [
            f"loamz-data/{item['id']}"
            for item in response.json()["data"]
            if item.get("kind") == "chat"
        ]
    except NotFoundError:
        raise
    except Exception:
        raise ServiceUnavailableError("Could not list Data models.") from None


async def tools(container: Container, caller: Caller, workspace: str) -> list[dict[str, object]]:
    data, broker = _settings(container, caller, workspace)
    try:
        found = await tools_for_data(data.url, data.audience, broker, caller, workspace, None)
        return [
            {
                "name": t.name,
                "remote_name": t.remote_name,
                "description": t.description,
                "input_schema": t.input_schema,
                "requires_approval": t.remote_name
                not in {"list_catalog", "sql_query", "knowledge_search"},
            }
            for t in found
        ]
    except Exception:
        raise ServiceUnavailableError("Could not list Data tools.") from None
