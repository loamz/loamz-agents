//! What starts work again and again, for always-on agents and workflows alike: a schedule (agents only) or a topic. An agent's
//! triggers are changed by its owner and the admins, a workflow's by the person who made it.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_kernel::Topic;
use loamz_agents_stores::{NewTrigger, Trigger, TriggerTarget, When};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    sessions::{Need, always_on_agent},
    state::Shared,
    workflows::visible,
};

const MAX_TRIGGERS_PER_TARGET: usize = 20;
const MAX_MESSAGE_CHARS: usize = 2000;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct TriggerPath {
    ws: String,
    id: String,
}

/// Whose triggers to list: name one of the two.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct TriggerFilter {
    always_on_agent_id: Option<String>,
    workflow_id: Option<String>,
}

/// Five cron fields (`0 9 * * 1-5`), read in a time zone (`Europe/Berlin`).
#[derive(Serialize, Deserialize, ToSchema)]
struct ScheduleView {
    cron: String,
    zone: String,
}

#[derive(Serialize, ToSchema)]
struct TriggerView {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    always_on_agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    workflow_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    schedule: Option<ScheduleView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    topic: Option<String>,
    /// What the agent is told when its schedule comes.
    message: String,
    created_by: String,
    created_ms: i64,
}

impl From<Trigger> for TriggerView {
    fn from(trigger: Trigger) -> Self {
        let schedule = (!trigger.cron.is_empty()).then_some(ScheduleView {
            cron: trigger.cron,
            zone: trigger.zone,
        });
        Self {
            id: trigger.id,
            always_on_agent_id: trigger.session,
            workflow_id: trigger.workflow,
            schedule,
            topic: (!trigger.topic.is_empty()).then_some(trigger.topic),
            message: trigger.message,
            created_by: trigger.created_by,
            created_ms: trigger.created_ms,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct TriggerList {
    items: Vec<TriggerView>,
}

/// Name what it starts (one of the two) and when (one of the two).
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewTriggerBody {
    always_on_agent_id: Option<String>,
    workflow_id: Option<String>,
    schedule: Option<ScheduleView>,
    /// Every message published to this topic wakes the agent or starts a run.
    topic: Option<String>,
    /// What the agent is told when its schedule comes, at most 2000 characters.
    #[serde(default)]
    message: String,
}

fn topic(name: &str) -> Result<Topic> {
    Topic::new(name).map_err(|e| Error::Invalid(e.0.into()))
}

/// What a trigger of this caller may target. Checking a workflow's owner and an agent's managers here keeps both routes the same.
enum Target {
    AlwaysOnAgent(String),
    Workflow(loamz_agents_stores::Workflow),
}

async fn target(
    app: &Shared,
    m: &Member,
    agent: Option<&str>,
    workflow: Option<&str>,
    need: Need,
) -> Result<Target> {
    match (agent, workflow) {
        (Some(agent), None) => {
            let found = always_on_agent(app, m, agent, need).await?;
            Ok(Target::AlwaysOnAgent(found.id))
        }
        (None, Some(workflow)) => {
            let found = visible(app, m, workflow).await?;
            if need == Need::Manage && found.owner != m.caller.subject {
                return Err(Error::Invalid(
                    "only the person who made a workflow changes it".into(),
                ));
            }
            Ok(Target::Workflow(found))
        }
        _ => Err(Error::Invalid(
            "name either always_on_agent_id or workflow_id".into(),
        )),
    }
}

async fn triggers_of(app: &Shared, m: &Member, target: &Target) -> Result<Vec<Trigger>> {
    Ok(match target {
        Target::AlwaysOnAgent(id) => app.triggers.of_agent(&m.ws, id).await?,
        Target::Workflow(w) => app.triggers.of_workflow(&m.ws, &w.id).await?,
    })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/triggers", operation_id = "triggers_list", tag = "triggers", params(WorkspacePath, TriggerFilter),
    summary = "What wakes an always-on agent, or what starts a workflow.",
    responses(
        (status = 200, description = "The triggers, oldest first.", body = TriggerList),
        (status = 400, description = "Neither or both were named.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn list(
    State(app): State<Shared>,
    m: Member,
    Query(filter): Query<TriggerFilter>,
) -> Result<Json<TriggerList>> {
    let agent = filter.always_on_agent_id.as_deref();
    let target = target(&app, &m, agent, filter.workflow_id.as_deref(), Need::Read).await?;
    let found = triggers_of(&app, &m, &target).await?;
    Ok(Json(TriggerList {
        items: found.into_iter().map(TriggerView::from).collect(),
    }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/triggers", operation_id = "triggers_create", tag = "triggers", params(WorkspacePath), request_body = NewTriggerBody,
    summary = "Wake an always-on agent on a schedule or a topic, or start a workflow on a topic.",
    description = "A schedule counts from now: times missed while no server ran are not made up for. A workflow starts only on a topic.",
    responses(
        (status = 201, description = "The trigger.", body = TriggerView),
        (status = 400, description = "The body is not valid, the schedule cannot be read, there are too many, or it is not the caller's to change.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "The agent or workflow is not visible to the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    m: Member,
    body: Bytes,
) -> Result<(StatusCode, Json<TriggerView>)> {
    let new: NewTriggerBody = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    if new.message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(Error::Invalid(format!(
            "a message is at most {MAX_MESSAGE_CHARS} characters"
        )));
    }
    let agent = new.always_on_agent_id.as_deref();
    let target = target(&app, &m, agent, new.workflow_id.as_deref(), Need::Manage).await?;
    if triggers_of(&app, &m, &target).await?.len() >= MAX_TRIGGERS_PER_TARGET {
        return Err(Error::Invalid(format!(
            "at most {MAX_TRIGGERS_PER_TARGET} triggers each"
        )));
    }

    let topic = new.topic.as_deref().map(topic).transpose()?;
    let when = match (&new.schedule, &topic) {
        (Some(schedule), None) => When::Schedule {
            cron: &schedule.cron,
            zone: &schedule.zone,
        },
        (None, Some(topic)) => When::Topic(topic),
        _ => return Err(Error::Invalid("give either a schedule or a topic".into())),
    };
    let target = match &target {
        Target::AlwaysOnAgent(id) => TriggerTarget::AlwaysOnAgent(id),
        Target::Workflow(w) => TriggerTarget::Workflow(w),
    };
    let trigger = NewTrigger {
        workspace: &m.ws,
        target,
        when,
        message: &new.message,
        by: &m.caller.subject,
    };
    let id = app
        .triggers
        .add(&trigger)
        .await?
        .map_err(|bad| Error::Invalid(bad.0.into()))?;
    let made = app.triggers.get(&m.ws, &id).await?.ok_or(Error::Internal)?;
    Ok((StatusCode::CREATED, Json(made.into())))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/triggers/{id}", operation_id = "triggers_delete", tag = "triggers", params(TriggerPath),
    summary = "Stop a trigger. A schedule's next time is forgotten.",
    responses(
        (status = 204, description = "Removed."),
        (status = 400, description = "It is not the caller's to change.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "There is no such trigger for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    let trigger = app.triggers.get(&m.ws, &id).await?.ok_or(Error::NotFound)?;
    target(
        &app,
        &m,
        trigger.session.as_deref(),
        trigger.workflow.as_deref(),
        Need::Manage,
    )
    .await?;
    if app.triggers.remove(&m.ws, &id, &m.caller.subject).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/triggers", list)
        .post("/api/v1/workspaces/{ws}/triggers", create)
        .delete("/api/v1/workspaces/{ws}/triggers/{id}", delete)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(list, create, delete), components(schemas(Problem)))]
pub struct Doc;
