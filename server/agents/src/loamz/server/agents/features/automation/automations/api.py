from __future__ import annotations

from typing import Annotated

from fastapi import APIRouter, Depends, Header, Request, Response, status

from loamz.server.agents.bootstrap.http import CallerDep, use
from loamz.server.agents.features.automation.automations.model import (
    AutomationIn,
    AutomationList,
    AutomationOut,
    AutomationPatch,
    FiringList,
    FiringOut,
)
from loamz.server.agents.features.automation.automations.service import (
    AutomationsService,
    automations,
)

Service = Annotated[AutomationsService, Depends(use(automations))]

router = APIRouter(prefix="/api/v1/automations", tags=["automations"])


@router.get("", response_model=AutomationList)
async def list_automations(caller: CallerDep, service: Service) -> AutomationList:
    """The person's automations: an agent that wakes by itself (a schedule, a webhook, or an event in Loamz Data)."""
    return await service.list(caller)


@router.post("", response_model=AutomationOut, status_code=status.HTTP_201_CREATED)
async def create_automation(
    body: AutomationIn, caller: CallerDep, service: Service
) -> AutomationOut:
    """Make one. A webhook's secret is in this answer and nowhere else; the principal token is never shown."""
    return await service.create(caller, body)


@router.get("/{automation_id}", response_model=AutomationOut)
async def get_automation(automation_id: str, caller: CallerDep, service: Service) -> AutomationOut:
    return await service.get(caller, automation_id)


@router.patch("/{automation_id}", response_model=AutomationOut)
async def change_automation(
    automation_id: str, body: AutomationPatch, caller: CallerDep, service: Service
) -> AutomationOut:
    return await service.patch(caller, automation_id, body)


@router.delete("/{automation_id}", status_code=204)
async def delete_automation(automation_id: str, caller: CallerDep, service: Service) -> Response:
    await service.delete(caller, automation_id)
    return Response(status_code=204)


@router.post("/{automation_id}/run", response_model=FiringOut, status_code=status.HTTP_202_ACCEPTED)
async def run_automation(automation_id: str, caller: CallerDep, service: Service) -> FiringOut:
    """Run it now."""
    return await service.run_now(caller, automation_id)


@router.get("/{automation_id}/runs", response_model=FiringList)
async def automation_runs(automation_id: str, caller: CallerDep, service: Service) -> FiringList:
    return await service.firings(caller, automation_id)


@router.post(
    "/{automation_id}/incoming", status_code=status.HTTP_202_ACCEPTED, include_in_schema=True
)
async def incoming(
    automation_id: str,
    request: Request,
    service: Service,
    x_webhook_secret: Annotated[str, Header()] = "",
    idempotency_key: Annotated[str, Header()] = "",
) -> dict[str, str]:
    """A webhook call from outside: no sign-in, only the secret in `X-Webhook-Secret`. A wrong secret and a missing automation both answer 404."""
    try:
        payload = await request.json()
    except ValueError:
        payload = {}
    return await service.incoming(automation_id, x_webhook_secret, payload, idempotency_key)
