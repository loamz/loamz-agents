"""Automations: an agent, or a workflow, that starts by itself (a schedule, a webhook, or something that happened in Loamz Data) and acts as its own service principal.

The principal's token is Data's (`lsp_…`, made by a workspace admin, with only the grants that admin gave). It is sealed in the row, never returned, and
used for Data only: a person's token is never kept for background work.
"""

from __future__ import annotations

from typing import Annotated, Literal

from pydantic import BaseModel, Field, model_validator

MAX_NAME_CHARS = 80
MAX_PROMPT_CHARS = 4000
EVENT_KINDS = ("run.succeeded", "run.failed", "table.committed", "file.arrived")
"""What Data publishes on a workspace's event feed (`GET /api/v1/workspaces/{ws}/events`)."""


class ScheduleWhen(BaseModel):
    kind: Literal["schedule"]
    cron: str = Field(default="", max_length=120)
    interval_seconds: int = Field(default=0, ge=0, le=31_536_000)
    timezone: str = Field(default="UTC", max_length=64)


class WebhookWhen(BaseModel):
    kind: Literal["webhook"]


class DataEventWhen(BaseModel):
    kind: Literal["data_event"]
    events: list[Literal["run.succeeded", "run.failed", "table.committed", "file.arrived"]] = Field(
        min_length=1, max_length=4
    )
    subject: str = Field(default="", max_length=300)
    """Only events about this object (a job, a table or a volume, by its full name); empty is any the principal may see."""


When = Annotated[ScheduleWhen | WebhookWhen | DataEventWhen, Field(discriminator="kind")]


class AutomationIn(BaseModel):
    name: str = Field(min_length=1, max_length=MAX_NAME_CHARS)
    agent_id: str = Field(default="", max_length=64)
    prompt: str = Field(default="", max_length=MAX_PROMPT_CHARS)
    workflow_id: str = Field(default="", max_length=64)
    """Start this published workflow instead of asking an agent. It gets what happened as its `event` parameter, if it declares one."""
    when: When
    principal_token: str = Field(min_length=12, max_length=400, repr=False)
    """The Data service principal this runs as. Written once; never shown again."""
    max_runs_per_day: int = Field(default=24, ge=1, le=500)

    @model_validator(mode="after")
    def _one_target(self) -> AutomationIn:
        if bool(self.agent_id) == bool(self.workflow_id):
            raise ValueError("name an agent (agent_id) or a workflow (workflow_id), one of the two")
        if self.agent_id and not self.prompt.strip():
            raise ValueError("an agent needs a prompt: what it is asked to do")
        return self


class AutomationPatch(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=MAX_NAME_CHARS)
    prompt: str | None = Field(default=None, min_length=1, max_length=MAX_PROMPT_CHARS)
    status: Literal["active", "paused"] | None = None
    max_runs_per_day: int | None = Field(default=None, ge=1, le=500)
    principal_token: str | None = Field(default=None, min_length=12, max_length=400, repr=False)


class AutomationOut(BaseModel):
    id: str
    name: str
    agent_id: str
    prompt: str
    workflow_id: str
    when: When
    status: str
    max_runs_per_day: int
    failures: int
    last_error: str
    thread_id: str | None
    next_run_at: float | None
    last_fired_at: float | None
    created_at: float
    webhook_secret: str | None = None
    """Shown once, when a webhook automation is made; only its hash is kept."""
    webhook_path: str | None = None


class AutomationList(BaseModel):
    items: list[AutomationOut]


class FiringOut(BaseModel):
    id: str
    automation_id: str
    cause: str
    status: str
    started_at: float
    finished_at: float | None
    summary: str
    error: str | None


class FiringList(BaseModel):
    items: list[FiringOut]
