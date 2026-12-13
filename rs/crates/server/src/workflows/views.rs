//! Only the owner sees unpublished edits. Runs retain the version they started with.

use super::service::{RunDetails, visible_version};
use crate::approvals::ApprovalView;
use loamz_agents_stores::{StepRow, Workflow};
use loamz_agents_workflows::Definition;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub(super) struct WorkflowView {
    id: String,
    name: String,
    mine: bool,
    /// The version people run; 0 when none is published.
    published_version: i64,
    latest_version: i64,
    created_ms: i64,
    updated_ms: i64,
}

pub(super) fn workflow_view(workflow: &Workflow, person: &str) -> WorkflowView {
    WorkflowView {
        id: workflow.id.clone(),
        name: workflow.name.clone(),
        mine: workflow.owner == person,
        published_version: workflow.published_version,
        latest_version: visible_version(workflow, person),
        created_ms: workflow.created_ms,
        updated_ms: workflow.updated_ms,
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct WorkflowList {
    pub(super) items: Vec<WorkflowView>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct WorkflowDetail {
    #[serde(flatten)]
    pub(super) workflow: WorkflowView,
    /// The definition of the version people run (or of the newest, for the owner).
    pub(super) definition: Option<Definition>,
}

/// How far one step of a run has got.
#[derive(Serialize, ToSchema)]
struct StepView {
    id: String,
    /// `pending`, `running`, `awaiting_approval`, `succeeded`, `failed` or `skipped`.
    state: String,
    output: String,
    error: String,
    /// Who decided an approval.
    decided_by: String,
}

fn step_view(step: StepRow) -> StepView {
    StepView {
        id: step.step_id,
        state: step.state,
        output: step.output,
        error: step.error,
        decided_by: step.decided_by,
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct RunView {
    id: String,
    workflow_id: String,
    workflow_name: String,
    version: i64,
    /// `running`, `succeeded`, `failed` or `stopped`.
    state: String,
    started_by: String,
    created_ms: i64,
    finished_ms: i64,
    steps: Vec<StepView>,
    /// What in it waits for the caller to decide.
    approvals: Vec<ApprovalView>,
}

pub(super) fn run_view((run, steps, approvals): RunDetails) -> RunView {
    RunView {
        id: run.id,
        workflow_id: run.workflow_id,
        workflow_name: run.workflow_name,
        version: run.version,
        state: run.state,
        started_by: run.started_by,
        created_ms: run.created_ms,
        finished_ms: run.finished_ms,
        steps: steps.into_iter().map(step_view).collect(),
        approvals: approvals.into_iter().map(ApprovalView::from).collect(),
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct RunList {
    /// The person's runs, newest first.
    pub(super) items: Vec<RunView>,
}
