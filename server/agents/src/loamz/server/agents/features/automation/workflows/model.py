"""Workflows as the API shows them. The definition itself (steps, conditions) is `loamz.runtime.kernel.agents.workflow_def.Workflow`: data, never code."""

from __future__ import annotations

from typing import Any

from pydantic import BaseModel, Field

MAX_WORKFLOWS_PER_USER = 50
MAX_VERSIONS = 100


class WorkflowIn(BaseModel):
    name: str = Field(min_length=1, max_length=80)
    data_workspace: str | None = Field(default=None, pattern=r"^[0-9a-f-]{8,64}$")
    """The Data workspace its agents act in (an agent step needs an agent of this workspace)."""
    definition: dict[str, Any] = Field(
        description="Workflow graph. A pipeline step uses kind: pipeline, pipeline (the Data ID), "
        "and optional params. String values can refer to workflow parameters or step results."
    )
    principal_token: str | None = Field(default=None, min_length=12, max_length=400, repr=False)
    """A Data service principal (`lsp_…`) the run acts as in Data. Written once, sealed, never shown."""


class WorkflowPatch(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=80)
    status: str | None = Field(default=None, pattern="^(draft|published|paused|retired)$")
    principal_token: str | None = Field(default=None, min_length=12, max_length=400, repr=False)


class WorkflowDraftIn(BaseModel):
    definition: dict[str, Any] = Field(
        description="Workflow graph. A pipeline step uses kind: pipeline, pipeline (the Data ID), "
        "and optional params. String values can refer to workflow parameters or step results."
    )


class WorkflowOut(BaseModel):
    id: str
    name: str
    data_workspace: str | None
    status: str
    published_version: int
    has_principal: bool
    draft: dict[str, Any]
    created_at: float
    updated_at: float


class WorkflowList(BaseModel):
    items: list[WorkflowOut]


class WorkflowVersionOut(BaseModel):
    version: int
    definition: dict[str, Any]
    published_by: str
    published_at: float


class WorkflowVersionList(BaseModel):
    items: list[WorkflowVersionOut]


class WorkflowValidateOut(BaseModel):
    valid: bool
    errors: list[str]


class WorkflowRunIn(BaseModel):
    params: dict[str, Any] = Field(default_factory=dict)
    version: int | None = Field(default=None, ge=1)
    """Which published version to run; the latest when omitted."""
    draft: bool = False
    """Try the current draft instead of a published version (the owner's own runs only)."""


class WorkflowRunOut(BaseModel):
    run_id: str
    workflow_id: str
    version: int
    status: str = Field(
        description="When needs_owner, the owner or starter can attach a fresh sign-in using POST /api/v1/workflow-runs/{run_id}/resume."
    )
    cause: str
    started_at: float


class WorkflowRunList(BaseModel):
    items: list[WorkflowRunOut]


class WorkflowApprovalOut(BaseModel):
    run_id: str
    workflow_id: str
    workflow_name: str
    step: str
    approvers: list[str]
    requested_at: float


class WorkflowApprovalList(BaseModel):
    items: list[WorkflowApprovalOut]


class WorkflowRunDetail(WorkflowRunOut):
    steps: dict[str, dict[str, Any]]
    pending: list[WorkflowApprovalOut]
    result: dict[str, Any] | None


class WorkflowDecisionIn(BaseModel):
    approved: bool
    comment: str = Field(default="", max_length=500)
