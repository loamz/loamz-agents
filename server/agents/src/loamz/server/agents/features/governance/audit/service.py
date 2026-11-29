"""Audit and workspace limits, visible only to a current Data workspace administrator."""

from __future__ import annotations

import re

import httpx

from loamz.engine.errors import NotFoundError
from loamz.runtime.auth.types import AsUser
from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.types.user import UserCtx
from loamz.server.agents.bootstrap.container import Container
from loamz.server.agents.features.directory.agents.model import AgentLimits
from loamz.server.agents.features.directory.agents.store import AgentsStore


class AuditService:
    def __init__(self, container: Container) -> None:
        self._c = container
        self.store = AgentsStore(container.database)

    async def require_admin(self, caller: Caller, workspace: str) -> None:
        data, broker = self._c.settings.data, self._c.exchange_broker
        if (
            caller.kind != "user"
            or not caller.token
            or not data.url
            or broker is None
            or not re.fullmatch(r"[0-9a-f-]{8,64}", workspace)
        ):
            raise NotFoundError("Workspace not found")
        user = UserCtx.of(caller.user_id, caller.tenant_id, groups=tuple(caller.groups))
        try:
            token = await broker.credential(
                user, AsUser(caller.token), audience=data.audience, scopes=frozenset(), ttl_s=120
            )
            async with httpx.AsyncClient(timeout=10, follow_redirects=False) as client:
                response = await client.get(
                    f"{data.url.rstrip('/')}/api/v1/workspaces/{workspace}",
                    headers={"Authorization": f"Bearer {token}"},
                )
            if response.status_code != 200:
                raise NotFoundError("Workspace not found")
            body = response.json()
            if body.get("admin") is not True or body.get("org_id") != caller.tenant_id:
                raise NotFoundError("Workspace not found")
        except NotFoundError:
            raise
        except Exception:
            raise NotFoundError("Workspace not found") from None

    async def limits(self, caller: Caller, workspace: str) -> AgentLimits:
        await self.require_admin(caller, workspace)
        return await self.store.workspace_limits(caller.tenant_id, workspace)

    async def set_limits(self, caller: Caller, workspace: str, limits: AgentLimits) -> AgentLimits:
        await self.require_admin(caller, workspace)
        await self.store.put_workspace_limits(caller.tenant_id, workspace, caller.user_id, limits)
        return limits

    async def list(
        self,
        caller: Caller,
        workspace: str,
        *,
        who: str | None,
        what: str | None,
        agent: str | None,
        run: str | None,
        since: float | None,
        until: float | None,
        limit: int,
        offset: int,
    ) -> list[dict[str, object]]:
        await self.require_admin(caller, workspace)
        return await self.store.audit_page(
            caller.tenant_id, workspace, who, what, agent, run, since, until, limit, offset
        )


def audit(container: Container) -> AuditService:
    return AuditService(container)
