//! Workflows: steps that need other steps, run by agents or waiting for a person to approve. A workflow is saved as versions that never
//! change, one published; a run starts from a version and keeps its own copy, so changing the workflow does not change what is running.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::{Run, StepRow, Waiting, Workflow};
use loamz_agents_workflows::Definition;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::service;
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkflowPath {
    ws: String,
    /// The workflow's id.
    id: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct RunPath {
    ws: String,
    /// The run's id.
    run: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct StepPath {
    ws: String,
    run: String,
    /// The step's id in the workflow.
    step: String,
}

#[derive(Serialize, ToSchema)]
struct WorkflowView {
    id: String,
    name: String,
    mine: bool,
    /// The version people run; 0 when none is published.
    published_version: i64,
    latest_version: i64,
    created_ms: i64,
    updated_ms: i64,
}

fn view(w: &Workflow, person: &str) -> WorkflowView {
    WorkflowView {
        id: w.id.clone(),
        name: w.name.clone(),
        mine: w.owner == person,
        published_version: w.published_version,
        latest_version: if w.owner == person {
            w.latest_version
        } else {
            w.published_version
        },
        created_ms: w.created_ms,
        updated_ms: w.updated_ms,
    }
}

#[derive(Serialize, ToSchema)]
struct WorkflowList {
    items: Vec<WorkflowView>,
}

#[derive(Serialize, ToSchema)]
struct WorkflowDetail {
    #[serde(flatten)]
    workflow: WorkflowView,
    /// The definition of the version people run (or of the newest, for the owner).
    definition: Option<Definition>,
}

#[derive(Deserialize, ToSchema)]
struct NewWorkflow {
    /// Unique in the workspace.
    name: String,
    definition: Definition,
}

#[derive(Deserialize, ToSchema)]
struct NewVersion {
    definition: Definition,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SavedWorkflowVersion)]
struct SavedVersion {
    version: i64,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PublishWorkflow)]
struct Publish {
    /// The version to publish, or 0 to take the workflow back.
    version: i64,
}

#[derive(Deserialize, ToSchema)]
struct StartRun {
    /// What the prompts may use as `{{ input.x }}`.
    #[serde(default)]
    input: Value,
}

/// How far one step of a run has got.
#[derive(Serialize, ToSchema)]
struct StepView {
    id: String,
    /// `pending`, `running`, `awaiting_approval`, `succeeded`, `failed` or `skipped`.
    state: String,
    output: String,
    error: String,
    attempt: i64,
    /// Who decided an approval.
    decided_by: String,
}

fn step_view(s: StepRow) -> StepView {
    StepView {
        id: s.step_id,
        state: s.state,
        output: s.output,
        error: s.error,
        attempt: s.attempt,
        decided_by: s.decided_by,
    }
}

#[derive(Serialize, ToSchema)]
struct RunView {
    id: String,
    workflow_id: String,
    workflow_name: String,
    version: i64,
    /// `running`, `succeeded`, `failed` or `cancelled`.
    state: String,
    started_by: String,
    created_ms: i64,
    finished_ms: i64,
    steps: Vec<StepView>,
}

fn run_view(r: Run, steps: Vec<StepRow>) -> RunView {
    RunView {
        id: r.id,
        workflow_id: r.workflow_id,
        workflow_name: r.workflow_name,
        version: r.version,
        state: r.state,
        started_by: r.started_by,
        created_ms: r.created_ms,
        finished_ms: r.finished_ms,
        steps: steps.into_iter().map(step_view).collect(),
    }
}

#[derive(Serialize, ToSchema)]
struct RunList {
    /// The person's runs, newest first.
    items: Vec<RunView>,
}

/// A step that waits for a decision.
#[derive(Serialize, ToSchema)]
struct WaitingView {
    run_id: String,
    workflow_name: String,
    step_id: String,
    started_by: String,
    waiting_since_ms: i64,
}

fn waiting_view(w: Waiting) -> WaitingView {
    WaitingView {
        run_id: w.run_id,
        workflow_name: w.workflow_name,
        step_id: w.step_id,
        started_by: w.started_by,
        waiting_since_ms: w.created_ms,
    }
}

#[derive(Serialize, ToSchema)]
struct WaitingList {
    items: Vec<WaitingView>,
}

#[derive(Deserialize, ToSchema)]
struct Decision {
    approve: bool,
    #[serde(default)]
    comment: String,
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflows", operation_id = "workflows_list", tag = "workflows", params(WorkspacePath),
    summary = "The workflows of the workspace: the ones the caller made and the ones published.",
    responses((status = 200, description = "The workflows, by name.", body = WorkflowList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<WorkflowList>> {
    let items = service::list(&app, &m)
        .await?
        .iter()
        .map(|w| view(w, &m.caller.subject))
        .collect();
    Ok(Json(WorkflowList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/workflows", operation_id = "workflows_create", tag = "workflows", params(WorkspacePath), request_body = NewWorkflow,
    summary = "Make a workflow. Its first version is saved but not published.",
    responses(
        (status = 201, description = "The workflow.", body = WorkflowView),
        (status = 400, description = "The definition cannot run, or the caller may only read in this workspace.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The name is taken in this workspace.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    m: Member,
    body: Bytes,
) -> Result<(StatusCode, Json<WorkflowView>)> {
    let req: NewWorkflow = parse(&body)?;
    let made = service::create(&app, &m, &req.name, &req.definition).await?;
    Ok((StatusCode::CREATED, Json(view(&made, &m.caller.subject))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflows/{id}", operation_id = "workflows_get", tag = "workflows", params(WorkflowPath),
    summary = "A workflow and the definition people run.",
    responses((status = 200, description = "The workflow.", body = WorkflowDetail), Unauthorized, (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<WorkflowDetail>> {
    let (w, definition) = service::get(&app, &m, &id).await?;
    Ok(Json(WorkflowDetail {
        workflow: view(&w, &m.caller.subject),
        definition,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/workflows/{id}", operation_id = "workflows_save_version", tag = "workflows", params(WorkflowPath), request_body = NewVersion,
    summary = "Save a new version. Only the person who made the workflow can; nothing changes for the workspace until it is published.",
    responses(
        (status = 200, description = "The number of the new version.", body = SavedVersion),
        (status = 400, description = "The definition cannot run, or the workflow is not the caller's.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn save_version(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Json<SavedVersion>> {
    let req: NewVersion = parse(&body)?;
    let version = service::save_version(&app, &m, &id, &req.definition).await?;
    Ok(Json(SavedVersion { version }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/workflows/{id}/publish", operation_id = "workflows_publish", tag = "workflows", params(WorkflowPath), request_body = Publish,
    summary = "Publish a version for the workspace to run, or with version 0 take the workflow back. Only the person who made it.",
    responses(
        (status = 204, description = "Done."),
        (status = 400, description = "There is no such version, or the workflow is not the caller's.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn publish(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let req: Publish = parse(&body)?;
    service::publish(&app, &m, &id, req.version).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/workflows/{id}", operation_id = "workflows_delete", tag = "workflows", params(WorkflowPath),
    summary = "Delete a workflow and its versions. Runs that started stay and finish. Only the person who made it.",
    responses(
        (status = 204, description = "Deleted."),
        (status = 400, description = "The workflow is not the caller's.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    service::delete(&app, &m, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/workflows/{id}/runs", operation_id = "workflows_start_run", tag = "workflows", params(WorkflowPath), request_body = StartRun,
    summary = "Start a run of the published version (the owner may run a version not yet published).",
    responses(
        (status = 201, description = "The run, with every step pending.", body = RunView),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The workflow is not published.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn start_run(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<(StatusCode, Json<RunView>)> {
    let req = if body.is_empty() {
        StartRun { input: Value::Null }
    } else {
        parse::<StartRun>(&body)?
    };
    let (run, steps) = service::start_run(&app, &m, &id, &req.input).await?;
    Ok((StatusCode::CREATED, Json(run_view(run, steps))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflow-runs", operation_id = "workflow_runs_list", tag = "workflows", params(WorkspacePath),
    summary = "The caller's runs, newest first.",
    responses((status = 200, description = "The runs.", body = RunList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn runs(State(app): State<Shared>, m: Member) -> Result<Json<RunList>> {
    let items = service::runs(&app, &m)
        .await?
        .into_iter()
        .map(|(run, steps)| run_view(run, steps))
        .collect();
    Ok(Json(RunList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflow-runs/{run}", operation_id = "workflow_runs_get", tag = "workflows", params(RunPath),
    summary = "A run and where each of its steps has got to. The person who started it, and the workflow's owner.",
    responses((status = 200, description = "The run.", body = RunView), Unauthorized, (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn run_get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<RunView>> {
    let (run, steps) = service::run(&app, &m, &id).await?;
    Ok(Json(run_view(run, steps)))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/workflow-runs/{run}/cancel", operation_id = "workflow_runs_cancel", tag = "workflows", params(RunPath),
    summary = "Cancel a run that is going: its steps that have not ended are skipped.",
    responses(
        (status = 204, description = "Cancelled."),
        Unauthorized,
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The run is over already.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn cancel(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    service::cancel(&app, &m, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/approvals", operation_id = "approvals_list", tag = "workflows", params(WorkspacePath),
    summary = "The steps waiting for the caller to decide: in runs they started and in workflows they made.",
    responses((status = 200, description = "The waiting steps, oldest first.", body = WaitingList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn approvals(State(app): State<Shared>, m: Member) -> Result<Json<WaitingList>> {
    let items = service::approvals(&app, &m)
        .await?
        .into_iter()
        .map(waiting_view)
        .collect();
    Ok(Json(WaitingList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/workflow-runs/{run}/steps/{step}/decision", operation_id = "approvals_decide", tag = "workflows", params(StepPath), request_body = Decision,
    summary = "Approve or refuse a step that waits. A refusal fails the step and everything after it is skipped.",
    responses(
        (status = 204, description = "Decided."),
        Unauthorized,
        (status = 404, description = "The run is not one the person may decide in, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The step is not waiting.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn decide(
    State(app): State<Shared>,
    m: Member,
    Path((_, id, step)): Path<(String, String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let d: Decision = parse(&body)?;
    service::decide(&app, &m, &id, &step, d.approve, &d.comment).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/workflows", list)
        .post("/api/v1/workspaces/{ws}/workflows", create)
        .get("/api/v1/workspaces/{ws}/workflows/{id}", get)
        .put("/api/v1/workspaces/{ws}/workflows/{id}", save_version)
        .post("/api/v1/workspaces/{ws}/workflows/{id}/publish", publish)
        .delete("/api/v1/workspaces/{ws}/workflows/{id}", delete)
        .post("/api/v1/workspaces/{ws}/workflows/{id}/runs", start_run)
        .get("/api/v1/workspaces/{ws}/workflow-runs", runs)
        .get("/api/v1/workspaces/{ws}/workflow-runs/{run}", run_get)
        .post("/api/v1/workspaces/{ws}/workflow-runs/{run}/cancel", cancel)
        .get("/api/v1/workspaces/{ws}/approvals", approvals)
        .post(
            "/api/v1/workspaces/{ws}/workflow-runs/{run}/steps/{step}/decision",
            decide,
        )
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(
        list,
        create,
        get,
        save_version,
        publish,
        delete,
        start_run,
        runs,
        run_get,
        cancel,
        approvals,
        decide
    ),
    components(schemas(Problem))
)]
pub struct Doc;
