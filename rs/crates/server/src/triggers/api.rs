//! What starts work again and again, for always-on agents and workflows alike: a schedule (agents only) or a topic. An agent's
//! triggers are changed by its owner and the admins, a workflow's by the person who made it.

use super::service;
use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_stores::Trigger;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    sessions::Need,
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
    member: Member,
    Query(filter): Query<TriggerFilter>,
) -> Result<Json<TriggerList>> {
    let agent = filter.always_on_agent_id.as_deref();
    let target = service::resolve_target(
        &app,
        &member,
        agent,
        filter.workflow_id.as_deref(),
        Need::Read,
    )
    .await?;
    let found = service::triggers_of(&app, &member, &target).await?;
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
    member: Member,
    body: Bytes,
) -> Result<(StatusCode, Json<TriggerView>)> {
    let new: NewTriggerBody = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    let schedule = new
        .schedule
        .as_ref()
        .map(|schedule| (schedule.cron.as_str(), schedule.zone.as_str()));
    let made = service::create(
        &app,
        &member,
        new.always_on_agent_id.as_deref(),
        new.workflow_id.as_deref(),
        schedule,
        new.topic.as_deref(),
        &new.message,
    )
    .await?;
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
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    if service::delete(&app, &member, &id).await? {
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
