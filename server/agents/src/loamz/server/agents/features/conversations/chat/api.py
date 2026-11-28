from __future__ import annotations

from typing import Annotated

from fastapi import APIRouter, Depends
from fastapi.responses import StreamingResponse

from loamz.server.agents.bootstrap.container import Container
from loamz.server.agents.bootstrap.http import CallerDep, RateLimit, container, use
from loamz.server.agents.features.conversations.chat.model import (
    ApprovalOut,
    CancelResponse,
    ChatRequest,
    HitlResponse,
    HitlStatus,
)
from loamz.server.agents.features.conversations.chat.service import ChatService, chat

Service = Annotated[ChatService, Depends(use(chat))]

router = APIRouter(tags=["chat"])


@router.post("/api/v1/chat", dependencies=[RateLimit])
async def start_chat(body: ChatRequest, caller: CallerDep, service: Service) -> StreamingResponse:
    await service.admit(caller, body)
    return StreamingResponse(
        service.chat(caller, body),
        media_type="text/event-stream",
        headers={"Cache-Control": "no-cache", "Connection": "keep-alive"},
    )


@router.get("/api/v1/stream/{thread_id}")
async def reconnect(thread_id: str, caller: CallerDep, service: Service) -> StreamingResponse:
    """Rejoin a conversation's run in progress (a console that reloaded while it waited for an approval): what happens next."""
    run_id, from_seq = await service.attach(caller, thread_id)
    return StreamingResponse(
        service.reconnect(run_id, from_seq),
        media_type="text/event-stream",
        headers={"Cache-Control": "no-cache", "Connection": "keep-alive"},
    )


@router.post("/api/v1/chat/respond/{request_id}")
async def respond_to_hitl(
    request_id: str, body: HitlResponse, caller: CallerDep, service: Service
) -> dict[str, object]:
    return await service.respond_hitl(caller, request_id, body)


@router.post("/api/v1/chat/{thread_id}/cancel", response_model=CancelResponse)
async def cancel_chat(thread_id: str, caller: CallerDep, service: Service) -> CancelResponse:
    return await service.cancel(caller, thread_id)


@router.get("/api/v1/hitl/status/{thread_id}", response_model=HitlStatus)
async def hitl_status(thread_id: str, caller: CallerDep, service: Service) -> HitlStatus:
    return await service.hitl_status(caller, thread_id)


@router.get("/api/v1/approvals", response_model=list[ApprovalOut])
async def list_approvals(caller: CallerDep, service: Service) -> list[ApprovalOut]:
    return await service.list_approvals(caller)


@router.get("/api/v1/data/workspaces/{workspace}/models")
async def data_models(
    workspace: str, caller: CallerDep, app: Annotated[Container, Depends(container)]
) -> list[str]:
    from loamz.server.agents.bootstrap.data_discovery import models

    return await models(app, caller, workspace)


@router.get("/api/v1/data/workspaces/{workspace}/tools")
async def data_tools(
    workspace: str, caller: CallerDep, app: Annotated[Container, Depends(container)]
) -> list[dict[str, object]]:
    from loamz.server.agents.bootstrap.data_discovery import tools

    return await tools(app, caller, workspace)
