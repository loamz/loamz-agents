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
    definition: dict[str, Any]
    principal_token: str | None = Field(default=None, min_length=12, max_length=400, repr=False)
    """A Data service principal (`lsp_…`) the run acts as in Data. Written once, sealed, never shown."""


class WorkflowPatch(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=80)
    status: str | None = Field(default=None, pattern="^(draft|published|paused|retired)$")
    principal_token: str | None = Field(default=None, min_length=12, max_length=400, repr=False)


class DraftIn(BaseModel):
    definition: dict[str, Any]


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


class VersionOut(BaseModel):
    version: int
    definition: dict[str, Any]
    published_by: str
    published_at: float


class VersionList(BaseModel):
    items: list[VersionOut]


class ValidateOut(BaseModel):
    valid: bool
    errors: list[str]


class RunIn(BaseModel):
    params: dict[str, Any] = Field(default_factory=dict)
    version: int | None = Field(default=None, ge=1)
    """Which published version to run; the latest when omitted."""


class RunOut(BaseModel):
    run_id: str
    workflow_id: str
    version: int
    status: str
    cause: str
    started_at: float


class RunList(BaseModel):
    items: list[RunOut]


class ApprovalOut(BaseModel):
    run_id: str
    workflow_id: str
    workflow_name: str
    step: str
    approvers: list[str]
    requested_at: float


class ApprovalList(BaseModel):
    items: list[ApprovalOut]


class RunDetail(RunOut):
    steps: dict[str, dict[str, Any]]
    pending: list[ApprovalOut]
    result: dict[str, Any] | None


class DecisionIn(BaseModel):
    approved: bool
    comment: str = Field(default="", max_length=500)
