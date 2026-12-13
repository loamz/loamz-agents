//! Saying something in a conversation, and stopping the answer. Sending only says that it was accepted: it is in the database then, and the
//! answer comes on the conversation's stream.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use loamz_agents_kernel::Event;
use loamz_agents_runtime::{Stopping, saved_id};
use loamz_agents_stores::{MAX_WAITING, NewMessage, Sent};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{
    SessionPath,
    access::{Need, reachable},
    agent, attach,
    elsewhere::elsewhere,
};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

const MAX_TEXT: usize = 100_000;
const MAX_ID: usize = 64;

/// What the person says.
#[derive(Deserialize, ToSchema)]
struct NewMessageBody {
    /// The client's own id for the message, such as a UUID: sent again with the same id, it counts once. Left out, every request is a new
    /// message.
    id: Option<String>,
    /// What is said; may be empty when files are sent.
    text: String,
    /// Files to send with it, by their path in the conversation's folder (volume `chat-{session}`), uploaded before. At most 8,
    /// 20 MiB together. The model sees pictures and small PDFs as they are, and reads the text of other documents.
    #[serde(default)]
    files: Vec<String>,
}

#[derive(Serialize, ToSchema)]
struct Accepted {
    /// The message's id in the conversation.
    id: String,
    /// Pass this to the stream as `after` to get everything that happens from here on.
    live: i64,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/sessions/{id}/messages", operation_id = "sessions_send", tag = "sessions", params(SessionPath), request_body = NewMessageBody,
    summary = "Say something in a conversation; the answer comes on its stream.",
    description = "The message is saved and will be answered, also when the client goes away. It may be sent while the agent is still answering: it reads the message at its next step. An agent uses connections as the person, and only the parts of them that it was given.",
    responses(
        (status = 202, description = "Saved.", body = Accepted),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The agent is gone or not published, or too many messages wait.", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "The workspace has used what its budget allows.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn send(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    parts: Parts,
    body: Bytes,
) -> Result<Response> {
    let message: NewMessageBody = super::conversations::parse(&body)?;
    if (message.text.trim().is_empty() && message.files.is_empty())
        || message.text.chars().count() > MAX_TEXT
    {
        return Err(Error::Invalid(format!(
            "a message is 1 to {MAX_TEXT} characters, or files"
        )));
    }
    let sent_as = message
        .id
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if sent_as.is_empty() || sent_as.len() > MAX_ID {
        return Err(Error::Invalid(format!("an id is 1 to {MAX_ID} bytes")));
    }
    let reached = reachable(&app, &m, &id, Need::Read).await?;
    let person_bound = reached.always_on.is_none();
    if person_bound && let Some(there) = elsewhere(&app, &m, &id, &parts, body).await? {
        return Ok(there);
    }
    // Better said now than as a failed answer.
    agent::check(&app, &m, &reached.session.agent, reached.session.version).await?;
    if let Some(window) = app.budgets.exhausted(&m.ws).await? {
        return Err(Error::Exhausted(window.used_up()));
    }
    let files = attach::accept(&app, &m.ws, &id, &message.files).await?;
    let new = NewMessage {
        id: &sent_as,
        text: &message.text,
        files: &files,
    };
    let live = saved_id(app.sessions.position(&id).await?);
    let person = Some((m.caller.subject.as_str(), app.runtime.server()));
    match app.sessions.send(&m.ws, &id, &new, person).await? {
        Sent::Accepted(id) | Sent::Already(id) => {
            Ok((StatusCode::ACCEPTED, Json(Accepted { id, live })).into_response())
        }
        Sent::Full => Err(Error::Conflict(format!(
            "{MAX_WAITING} messages already wait here to be read"
        ))),
        Sent::NoSession => Err(Error::NotFound),
    }
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/sessions/{id}/stop", operation_id = "sessions_stop", tag = "sessions", params(SessionPath),
    summary = "Stop the answer that is being written.",
    description = "What was said so far is kept. A message that the agent has not read yet stays, and is answered next or together with the next one.",
    responses(
        (status = 204, description = "It stops; the stream says `run.failed` with the reason `stopped`."),
        Unauthorized,
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Nothing is being answered.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn stop(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    parts: Parts,
) -> Result<Response> {
    let reached = reachable(&app, &m, &id, Need::Read).await?;
    let person_bound = reached.always_on.is_none();
    if person_bound && let Some(there) = elsewhere(&app, &m, &id, &parts, Bytes::new()).await? {
        return Ok(there);
    }
    if !stop_answer(&app, &m.ws, &id).await? {
        return Err(Error::Conflict("nothing is being answered".into()));
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Stops the answer being written in a session; `false` when nothing is being answered. What was said so far is kept.
pub(crate) async fn stop_answer(app: &Shared, workspace: &str, id: &str) -> Result<bool> {
    let stopping = match app.tasks.current(id).await? {
        Some(task) => app.runtime.stop(workspace, &task).await?,
        None => Stopping::Over,
    };
    match stopping {
        Stopping::Asked => Ok(true),
        Stopping::Stopped => {
            // Nobody works on it, so nobody else tells those who watch.
            let live = app.lives.of(id);
            live.at(app.sessions.position(id).await?, 0);
            let stopped = Event::Failed { reason: "stopped" };
            live.push(stopped.kind(), stopped.data());
            Ok(true)
        }
        Stopping::Over | Stopping::Unknown => Ok(false),
    }
}

pub(super) fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/workspaces/{ws}/sessions/{id}/messages", send)
        .post("/api/v1/workspaces/{ws}/sessions/{id}/stop", stop)
}

#[derive(utoipa::OpenApi)]
#[openapi(paths(send, stop))]
pub(super) struct Doc;
