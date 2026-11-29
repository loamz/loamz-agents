from __future__ import annotations

from typing import Annotated

from fastapi import APIRouter, Depends, Response, status

from loamz.server.agents.bootstrap.http import CallerDep, use
from loamz.server.agents.features.automation.workflows.model import (
    WorkflowApprovalList,
    WorkflowDecisionIn,
    WorkflowDraftIn,
    WorkflowIn,
    WorkflowList,
    WorkflowOut,
    WorkflowPatch,
    WorkflowRunDetail,
    WorkflowRunIn,
    WorkflowRunList,
    WorkflowRunOut,
    WorkflowValidateOut,
    WorkflowVersionList,
)
from loamz.server.agents.features.automation.workflows.service import WorkflowsService, workflows

Service = Annotated[WorkflowsService, Depends(use(workflows))]

router = APIRouter(tags=["workflows"])


@router.get("/api/v1/workflows", response_model=WorkflowList)
async def list_workflows(caller: CallerDep, service: Service) -> WorkflowList:
    """The person's workflows: steps (an agent, an approval, a branch, a wait) run durably, in order, with nothing held while they wait."""
    return await service.list(caller)


@router.post("/api/v1/workflows", response_model=WorkflowOut, status_code=status.HTTP_201_CREATED)
async def create_workflow(body: WorkflowIn, caller: CallerDep, service: Service) -> WorkflowOut:
    """Make one as a draft. A service principal token is sealed and never shown again."""
    return await service.create(caller, body)


@router.get("/api/v1/workflows/{workflow_id}", response_model=WorkflowOut)
async def get_workflow(workflow_id: str, caller: CallerDep, service: Service) -> WorkflowOut:
    return await service.get(caller, workflow_id)


@router.patch("/api/v1/workflows/{workflow_id}", response_model=WorkflowOut)
async def change_workflow(
    workflow_id: str, body: WorkflowPatch, caller: CallerDep, service: Service
) -> WorkflowOut:
    return await service.patch(caller, workflow_id, body)


@router.delete("/api/v1/workflows/{workflow_id}", status_code=status.HTTP_204_NO_CONTENT)
async def delete_workflow(workflow_id: str, caller: CallerDep, service: Service) -> Response:
    await service.delete(caller, workflow_id)
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.put("/api/v1/workflows/{workflow_id}/draft", response_model=WorkflowOut)
async def put_draft(
    workflow_id: str, body: WorkflowDraftIn, caller: CallerDep, service: Service
) -> WorkflowOut:
    """Replace the draft. It is checked to be a definition; what else is wrong with it (an agent you do not have) `validate` says."""
    return await service.put_draft(caller, workflow_id, body.definition)


@router.post("/api/v1/workflows/{workflow_id}/validate", response_model=WorkflowValidateOut)
async def validate_draft(
    workflow_id: str, caller: CallerDep, service: Service
) -> WorkflowValidateOut:
    return await service.validate(caller, workflow_id)


@router.post("/api/v1/workflows/{workflow_id}/publish", response_model=WorkflowOut)
async def publish_workflow(workflow_id: str, caller: CallerDep, service: Service) -> WorkflowOut:
    """Freeze the draft as the next version. A published version never changes; runs going keep theirs."""
    return await service.publish(caller, workflow_id)


@router.get("/api/v1/workflows/{workflow_id}/versions", response_model=WorkflowVersionList)
async def list_versions(
    workflow_id: str, caller: CallerDep, service: Service
) -> WorkflowVersionList:
    return await service.versions(caller, workflow_id)


@router.post(
    "/api/v1/workflows/{workflow_id}/runs",
    response_model=WorkflowRunOut,
    status_code=status.HTTP_202_ACCEPTED,
)
async def start_run(
    workflow_id: str, caller: CallerDep, service: Service, body: WorkflowRunIn | None = None
) -> WorkflowRunOut:
    return await service.start(caller, workflow_id, body or WorkflowRunIn())


@router.get("/api/v1/workflows/{workflow_id}/runs", response_model=WorkflowRunList)
async def list_runs(workflow_id: str, caller: CallerDep, service: Service) -> WorkflowRunList:
    return await service.runs(caller, workflow_id)


@router.get("/api/v1/workflow-runs/{run_id}", response_model=WorkflowRunDetail)
async def get_run(run_id: str, caller: CallerDep, service: Service) -> WorkflowRunDetail:
    """The run's steps and result from its journal, and the approvals it waits for."""
    return await service.run_detail(caller, run_id)


@router.post(
    "/api/v1/workflow-runs/{run_id}/resume",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={404: {"description": "Run is absent or cannot be resumed by this person"}},
)
async def resume_run(run_id: str, caller: CallerDep, service: Service) -> Response:
    """Attach the owner's fresh sign-in when a run reports needs_owner."""
    await service.resume(caller, run_id)
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.post("/api/v1/workflow-runs/{run_id}/cancel", status_code=status.HTTP_204_NO_CONTENT)
async def cancel_run(run_id: str, caller: CallerDep, service: Service) -> Response:
    await service.cancel(caller, run_id)
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.get("/api/v1/workflow-approvals", response_model=WorkflowApprovalList)
async def list_approvals(caller: CallerDep, service: Service) -> WorkflowApprovalList:
    """What waits for this person to approve."""
    return await service.approvals(caller)


@router.post(
    "/api/v1/workflow-runs/{run_id}/approvals/{step}", status_code=status.HTTP_204_NO_CONTENT
)
async def decide(
    run_id: str, step: str, body: WorkflowDecisionIn, caller: CallerDep, service: Service
) -> Response:
    """Approve or reject. Someone the definition does not name gets 404."""
    await service.decide(caller, run_id, step, body)
    return Response(status_code=status.HTTP_204_NO_CONTENT)
