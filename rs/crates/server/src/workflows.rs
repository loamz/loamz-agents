//! Workflows: steps that need other steps, run by agents or waiting for a person to approve. A workflow is saved as versions that never
//! change, one published; a run starts from a version and keeps its own copy, so changing the workflow does not change what is running.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::{Run, StepRow, Waiting, Workflow};
use loamz_agents_workflows::{Definition, Kind, validate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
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

/// A definition that can run, naming only agents the saver can see in this workspace.
async fn check(app: &Shared, m: &Member, definition: &Definition) -> Result<()> {
    validate(definition).map_err(|e| Error::Invalid(e.0))?;
    for step in &definition.steps {
        if let Kind::Agent { agent_id, .. } = &step.kind {
            let agent = app.agents.get(&m.ws, agent_id).await?;
            let visible =
                agent.is_some_and(|a| a.owner == m.caller.subject || a.published_version > 0);
            if !visible {
                return Err(Error::Invalid(format!(
                    "step {} names an agent that is not in this workspace",
                    step.id
                )));
            }
        }
    }
    Ok(())
}

pub(crate) async fn visible(app: &Shared, m: &Member, id: &str) -> Result<Workflow> {
    let w = app.workflows.get(&m.ws, id).await?.ok_or(Error::NotFound)?;
    if w.owner == m.caller.subject || w.published_version > 0 {
        Ok(w)
    } else {
        Err(Error::NotFound)
    }
}

fn only_the_owner(w: &Workflow, m: &Member) -> Result<()> {
    if w.owner == m.caller.subject {
        Ok(())
    } else {
        Err(Error::Invalid(
            "only the person who made a workflow changes it".into(),
        ))
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflows", operation_id = "workflows_list", tag = "workflows", params(WorkspacePath),
    summary = "The workflows of the workspace: the ones the caller made and the ones published.",
    responses((status = 200, description = "The workflows, by name.", body = WorkflowList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<WorkflowList>> {
    let items = app
        .workflows
        .list(&m.ws, &m.caller.subject)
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
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The name is taken in this workspace.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    m: Member,
    body: Bytes,
) -> Result<(StatusCode, Json<WorkflowView>)> {
    if !m.standing.may_build() {
        return Err(Error::Invalid("a viewer cannot make workflows".into()));
    }
    let req: NewWorkflow = parse(&body)?;
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(Error::Invalid("a name is 1 to 80 characters".into()));
    }
    check(&app, &m, &req.definition).await?;
    let text = serde_json::to_string(&req.definition).map_err(|_| Error::Internal)?;
    let made = app
        .workflows
        .create(&m.ws, &m.caller.subject, name, &text)
        .await?
        .ok_or_else(|| {
            Error::Conflict(format!("a workflow named {name} exists in this workspace"))
        })?;
    Ok((StatusCode::CREATED, Json(view(&made, &m.caller.subject))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflows/{id}", operation_id = "workflows_get", tag = "workflows", params(WorkflowPath),
    summary = "A workflow and the definition people run.",
    responses((status = 200, description = "The workflow.", body = WorkflowDetail), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<WorkflowDetail>> {
    let w = visible(&app, &m, &id).await?;
    let shown = if w.owner == m.caller.subject {
        w.latest_version
    } else {
        w.published_version
    };
    let definition = match app.workflows.version(&w.id, shown).await? {
        Some(v) => serde_json::from_str(&v.definition).ok(),
        None => None,
    };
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
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn save_version(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Json<SavedVersion>> {
    let w = visible(&app, &m, &id).await?;
    only_the_owner(&w, &m)?;
    let req: NewVersion = parse(&body)?;
    check(&app, &m, &req.definition).await?;
    let text = serde_json::to_string(&req.definition).map_err(|_| Error::Internal)?;
    Ok(Json(SavedVersion {
        version: app
            .workflows
            .add_version(&w, &text, &m.caller.subject)
            .await?,
    }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/workflows/{id}/publish", operation_id = "workflows_publish", tag = "workflows", params(WorkflowPath), request_body = Publish,
    summary = "Publish a version for the workspace to run, or with version 0 take the workflow back. Only the person who made it.",
    responses(
        (status = 204, description = "Done."),
        (status = 400, description = "There is no such version, or the workflow is not the caller's.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn publish(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let w = visible(&app, &m, &id).await?;
    only_the_owner(&w, &m)?;
    let req: Publish = parse(&body)?;
    if req.version != 0 && app.workflows.version(&w.id, req.version).await?.is_none() {
        return Err(Error::Invalid(format!(
            "the workflow has no version {}",
            req.version
        )));
    }
    app.workflows
        .publish(&w, req.version, &m.caller.subject)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/workflows/{id}", operation_id = "workflows_delete", tag = "workflows", params(WorkflowPath),
    summary = "Delete a workflow and its versions. Runs that started stay and finish. Only the person who made it.",
    responses(
        (status = 204, description = "Deleted."),
        (status = 400, description = "The workflow is not the caller's.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    let w = visible(&app, &m, &id).await?;
    only_the_owner(&w, &m)?;
    app.workflows.delete(&w, &m.caller.subject).await?;
    if let Ok(actor) = loamz_agents_kernel::Actor::new("workflow", &w.id) {
        app.bus.forget(&w.workspace, &actor).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Starts a run of `version` of a workflow for `by` with `input`: the run keeps a copy of the definition and every step starts pending.
pub(crate) async fn begin(
    app: &Shared,
    w: &Workflow,
    version: i64,
    by: &str,
    input: &Value,
) -> Result<String> {
    let v = app
        .workflows
        .version(&w.id, version)
        .await?
        .ok_or(Error::Internal)?;
    let definition: Definition =
        serde_json::from_str(&v.definition).map_err(|_| Error::Internal)?;
    let ids: Vec<String> = definition.steps.iter().map(|s| s.id.clone()).collect();
    let input = serde_json::to_string(input).map_err(|_| Error::Internal)?;
    Ok(app
        .workflows
        .start_run(w, version, &v.definition, &ids, by, &input)
        .await?)
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/workflows/{id}/runs", operation_id = "workflows_start_run", tag = "workflows", params(WorkflowPath), request_body = StartRun,
    summary = "Start a run of the published version (the owner may run a version not yet published).",
    responses(
        (status = 201, description = "The run, with every step pending.", body = RunView),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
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
    let w = visible(&app, &m, &id).await?;
    let req = if body.is_empty() {
        StartRun { input: Value::Null }
    } else {
        parse::<StartRun>(&body)?
    };
    let version = if w.published_version > 0 {
        w.published_version
    } else if w.owner == m.caller.subject {
        w.latest_version
    } else {
        return Err(Error::Conflict("the workflow is not published".into()));
    };
    let run_id = begin(&app, &w, version, &m.caller.subject, &req.input).await?;
    let run = app
        .workflows
        .run(&m.ws, &m.caller.subject, &run_id)
        .await?
        .ok_or(Error::Internal)?;
    let steps = app.workflows.steps(&run_id).await?;
    Ok((StatusCode::CREATED, Json(run_view(run, steps))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflow-runs", operation_id = "workflow_runs_list", tag = "workflows", params(WorkspacePath),
    summary = "The caller's runs, newest first.",
    responses((status = 200, description = "The runs.", body = RunList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn runs(State(app): State<Shared>, m: Member) -> Result<Json<RunList>> {
    let mut items = Vec::new();
    for r in app.workflows.runs(&m.ws, &m.caller.subject, 50).await? {
        let steps = app.workflows.steps(&r.id).await?;
        items.push(run_view(r, steps));
    }
    Ok(Json(RunList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflow-runs/{run}", operation_id = "workflow_runs_get", tag = "workflows", params(RunPath),
    summary = "A run and where each of its steps has got to. The person who started it, and the workflow's owner.",
    responses((status = 200, description = "The run.", body = RunView), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn run_get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<RunView>> {
    let run = app
        .workflows
        .run(&m.ws, &m.caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    let steps = app.workflows.steps(&run.id).await?;
    Ok(Json(run_view(run, steps)))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/workflow-runs/{run}/cancel", operation_id = "workflow_runs_cancel", tag = "workflows", params(RunPath),
    summary = "Cancel a run that is going: its steps that have not ended are skipped.",
    responses(
        (status = 204, description = "Cancelled."),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The run is over already.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn cancel(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    let run = app
        .workflows
        .run(&m.ws, &m.caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    if app.workflows.cancel(&run, &m.caller.subject).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::Conflict("the run is over already".into()))
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/approvals", operation_id = "approvals_list", tag = "workflows", params(WorkspacePath),
    summary = "The steps waiting for the caller to decide: in runs they started and in workflows they made.",
    responses((status = 200, description = "The waiting steps, oldest first.", body = WaitingList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn approvals(State(app): State<Shared>, m: Member) -> Result<Json<WaitingList>> {
    let items = app
        .workflows
        .waiting_for(&m.ws, &m.caller.subject)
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
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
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
    let run = app
        .workflows
        .run(&m.ws, &m.caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    let d: Decision = parse(&body)?;
    if d.comment.chars().count() > 2000 {
        return Err(Error::Invalid(
            "a comment is at most 2000 characters".into(),
        ));
    }
    if app
        .workflows
        .decide(&run, &step, &m.caller.subject, d.approve, &d.comment)
        .await?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::Conflict(
            "the step is not waiting for a decision".into(),
        ))
    }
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
