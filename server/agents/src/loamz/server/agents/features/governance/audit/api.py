"""Audit records and per-workspace agent limits."""

from __future__ import annotations

import json
from typing import Annotated, Literal

from fastapi import APIRouter, Depends, Query
from fastapi.responses import Response

from loamz.server.agents.bootstrap.http import CallerDep, use
from loamz.server.agents.features.directory.agents.model import AgentLimits
from loamz.server.agents.features.governance.audit.service import AuditService, audit

Service = Annotated[AuditService, Depends(use(audit))]
router = APIRouter(tags=["audit"])


@router.get("/api/v1/audit")
async def events(
    caller: CallerDep,
    service: Service,
    workspace: str,
    who: str | None = None,
    what: str | None = None,
    agent: str | None = None,
    run: str | None = None,
    since: float | None = None,
    until: float | None = None,
    limit: Annotated[int, Query(ge=1, le=500)] = 100,
    offset: Annotated[int, Query(ge=0)] = 0,
    format: Literal["json", "ndjson"] = "json",
) -> object:
    rows = await service.list(
        caller,
        workspace,
        who=who,
        what=what,
        agent=agent,
        run=run,
        since=since,
        until=until,
        limit=limit,
        offset=offset,
    )
    if format == "ndjson":
        return Response(
            "".join(json.dumps(row, separators=(",", ":")) + "\n" for row in rows),
            media_type="application/x-ndjson",
        )
    return {"items": rows, "next_offset": offset + len(rows) if len(rows) == limit else None}


@router.get("/api/v1/workspaces/{workspace}/agent-limits", response_model=AgentLimits)
async def get_limits(workspace: str, caller: CallerDep, service: Service) -> AgentLimits:
    return await service.limits(caller, workspace)


@router.put("/api/v1/workspaces/{workspace}/agent-limits", response_model=AgentLimits)
async def put_limits(
    workspace: str, body: AgentLimits, caller: CallerDep, service: Service
) -> AgentLimits:
    return await service.set_limits(caller, workspace, body)
