//! Topics and triggers. Anyone in a workspace who may build can publish to a topic; a workflow listens to the topics its owner names, and
//! each message on one starts a run of it with the message as its input.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_kernel::Topic;
use loamz_agents_stores::{MAX_BODY, NewEvent, PublishResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
    workflows::visible,
};

const MAX_TOPICS: usize = 20;
const MAX_ID: usize = 128;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct TopicPath {
    ws: String,
    /// The topic's name: 1 to 128 letters, digits and `.` `-` `_` `:`.
    topic: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkflowPath {
    ws: String,
    /// The workflow's id.
    id: String,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = TopicMessage)]
struct NewMessage {
    /// The sender's own id for it, at most 128 characters. Sending the same id to a topic again changes nothing.
    id: Option<String>,
    /// The message itself: any JSON. A workflow that listens gets it as `{{ input }}`.
    #[serde(default)]
    body: Value,
}

#[derive(Serialize, ToSchema)]
struct Published {
    /// The message's id here.
    id: String,
    /// How many listeners it started something for; 0 when it was sent before.
    delivered: usize,
}

#[derive(Serialize, Deserialize, ToSchema)]
struct Triggers {
    /// The topics whose messages start a run of the workflow.
    topics: Vec<String>,
}

fn topic(name: &str) -> Result<Topic> {
    Topic::new(name).map_err(|e| Error::Invalid(e.0.into()))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/topics/{topic}/messages", operation_id = "topics_publish", tag = "topics", params(TopicPath), request_body = NewMessage,
    summary = "Publish a message to a topic. Every workflow that listens to it starts a run.",
    responses(
        (status = 202, description = "Every listener has it, or had it before.", body = Published),
        (status = 400, description = "The topic or the body is not valid, or the caller may only read in this workspace.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Too much is waiting in the workspace; send it again later.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn publish(
    State(app): State<Shared>,
    m: Member,
    Path((_, name)): Path<(String, String)>,
    bytes: Bytes,
) -> Result<(StatusCode, Json<Published>)> {
    if !m.standing.may_build() {
        return Err(Error::Invalid("a viewer cannot publish".into()));
    }
    let topic = topic(&name)?;
    if topic.name().starts_with(crate::events::PREFIX) {
        return Err(Error::Invalid(
            "topics starting with data. carry what Loamz Data says happened; nobody else publishes there".into(),
        ));
    }
    let req: NewMessage = serde_json::from_slice(&bytes)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    let id = req.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if id.is_empty() || id.len() > MAX_ID || id.chars().any(char::is_control) {
        return Err(Error::Invalid(format!("an id is 1 to {MAX_ID} characters")));
    }
    let body = serde_json::to_string(&req.body).map_err(|_| Error::Internal)?;
    if body.len() > MAX_BODY {
        return Err(Error::Invalid(format!(
            "a message is at most {MAX_BODY} bytes"
        )));
    }
    let event = NewEvent {
        topic: &topic,
        id: &id,
        body: &body,
        person: Some(&m.caller.subject),
    };
    let (id, delivered) = match app.events.publish(&m.ws, &event).await? {
        PublishResult::Delivered(id, listeners) => (id, listeners),
        PublishResult::Duplicate(id) => (id, 0),
        PublishResult::WorkspaceOverloaded => {
            return Err(Error::Unavailable(
                "too much is waiting in this workspace; send it again later".into(),
            ));
        }
    };
    Ok((StatusCode::ACCEPTED, Json(Published { id, delivered })))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflows/{id}/triggers", operation_id = "workflows_triggers_get", tag = "workflows", params(WorkflowPath),
    summary = "The topics that start this workflow.",
    responses(
        (status = 200, description = "The topics.", body = Triggers),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<Triggers>> {
    let w = visible(&app, &m, &id).await?;
    let topics = app.workflows.topics(&w.id).await?;
    Ok(Json(Triggers { topics }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/workflows/{id}/triggers", operation_id = "workflows_triggers_set", tag = "workflows", params(WorkflowPath), request_body = Triggers,
    summary = "Set the topics that start this workflow, replacing the list. Only the person who made it.",
    responses(
        (status = 200, description = "The topics now.", body = Triggers),
        (status = 400, description = "A topic is not valid, there are too many, or the workflow is not the caller's.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn set(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    bytes: Bytes,
) -> Result<Json<Triggers>> {
    let w = visible(&app, &m, &id).await?;
    if w.owner != m.caller.subject {
        return Err(Error::Invalid(
            "only the person who made a workflow changes it".into(),
        ));
    }
    let req: Triggers = serde_json::from_slice(&bytes)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    if req.topics.len() > MAX_TOPICS {
        return Err(Error::Invalid(format!(
            "a workflow has at most {MAX_TOPICS} triggers"
        )));
    }
    let topics = req
        .topics
        .iter()
        .map(|t| topic(t))
        .collect::<Result<Vec<_>>>()?;
    app.workflows.listen(&w, &topics, &m.caller.subject).await?;
    get(State(app), m, Path((String::new(), id))).await
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/workspaces/{ws}/topics/{topic}/messages", publish)
        .get("/api/v1/workspaces/{ws}/workflows/{id}/triggers", get)
        .put("/api/v1/workspaces/{ws}/workflows/{id}/triggers", set)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(publish, get, set), components(schemas(Problem)))]
pub struct Doc;
