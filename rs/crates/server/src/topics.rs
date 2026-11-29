//! Topics and triggers. Anything in a workspace that may build can publish to a topic; a workflow listens to the topics its owner
//! names, and each message on one starts a run of it with the message as its input.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_kernel::{Actor, Topic};
use loamz_agents_stores::MAX_BODY;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
    workflows::visible,
};

const MAX_TOPICS: usize = 20;
const MAX_KIND: usize = 64;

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
    /// What happened, in a few words (`order.created`).
    #[serde(default)]
    kind: String,
    /// The message itself: any JSON. A workflow that listens gets it as `{{ input }}`.
    #[serde(default)]
    body: Value,
}

#[derive(Serialize, ToSchema)]
struct Published {
    /// How many listeners the message was written for.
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
        (status = 202, description = "Written for each listener; they are handled shortly.", body = Published),
        (status = 400, description = "The topic or the body is not valid, or the caller may only read in this workspace.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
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
    if req.kind.chars().count() > MAX_KIND || req.kind.chars().any(char::is_control) {
        return Err(Error::Invalid(format!(
            "a kind is at most {MAX_KIND} characters"
        )));
    }
    let body = serde_json::to_string(&req.body).map_err(|_| Error::Internal)?;
    if body.len() > MAX_BODY {
        return Err(Error::Invalid(format!(
            "a message is at most {MAX_BODY} bytes"
        )));
    }
    let from = Actor::new("user", &m.caller.subject)
        .map_or_else(|_| "user/unknown".to_owned(), |a| a.to_string());
    let delivered = app
        .bus
        .publish(&m.ws, &topic, &from, &req.kind, &body)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(Published { delivered })))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflows/{id}/triggers", operation_id = "workflows_triggers_get", tag = "workflows", params(WorkflowPath),
    summary = "The topics that start this workflow.",
    responses(
        (status = 200, description = "The topics.", body = Triggers),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<Triggers>> {
    let w = visible(&app, &m, &id).await?;
    let actor = Actor::new("workflow", &w.id).map_err(|_| Error::Internal)?;
    Ok(Json(Triggers {
        topics: app.bus.subscriptions(&m.ws, &actor).await?,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/workflows/{id}/triggers", operation_id = "workflows_triggers_set", tag = "workflows", params(WorkflowPath), request_body = Triggers,
    summary = "Set the topics that start this workflow, replacing the list. Only the person who made it.",
    responses(
        (status = 200, description = "The topics now.", body = Triggers),
        (status = 400, description = "A topic is not valid, there are too many, or the workflow is not the caller's.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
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
    let actor = Actor::new("workflow", &w.id).map_err(|_| Error::Internal)?;
    app.bus
        .set_subscriptions(&m.ws, &actor, &topics, &m.caller.subject)
        .await?;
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
