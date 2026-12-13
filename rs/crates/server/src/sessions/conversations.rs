//! The HTTP side of conversations: start one, list them, read one, rename and delete.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_kernel::Entry;
use loamz_agents_runtime::saved_id;
use loamz_agents_stores::{
    Deletion, Doing, NewSession, PendingApproval, SessionKind, SessionRow, Talk,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{SessionPath, agent, elsewhere::own};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

const MAX_TITLE: usize = 200;

/// A workspace. The person's own conversations in it are all they see.
#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

/// A conversation with an agent.
#[derive(Serialize, ToSchema)]
struct SessionView {
    id: String,
    /// What was first said in it, until it is renamed.
    title: String,
    /// The agent it talks to; empty for the plain assistant.
    agent_id: String,
    created_ms: i64,
    updated_ms: i64,
}

impl From<SessionRow> for SessionView {
    fn from(row: SessionRow) -> Self {
        Self {
            id: row.id,
            title: row.title,
            agent_id: row.agent,
            created_ms: row.created_ms,
            updated_ms: row.updated_ms,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct SessionList {
    /// The person's conversations in the workspace, the one touched last first.
    items: Vec<SessionView>,
}

/// A tool the assistant asked for.
#[derive(Serialize, ToSchema)]
struct ToolCallView {
    id: String,
    name: String,
    arguments: serde_json::Value,
}

/// One thing said in a conversation, or done in it.
#[derive(Serialize, ToSchema)]
struct MessageView {
    id: String,
    /// `user`, `assistant`, or `tool` (a tool's answer).
    role: String,
    text: String,
    /// The tools the assistant asked for.
    calls: Vec<ToolCallView>,
    /// For a `tool` message: the call it answers.
    call_id: Option<String>,
    /// For a `tool` message: the call did not succeed.
    failed: bool,
    /// The files sent with it, by their path in the conversation's folder.
    files: Vec<String>,
    /// The agent has not read it yet. These come last.
    unread: bool,
    created_ms: i64,
}

impl MessageView {
    fn new(entry: Entry, unread: bool) -> Self {
        let message = entry.message;
        let call = |c: loamz_agents_kernel::ToolCall| ToolCallView {
            id: c.id,
            name: c.name,
            arguments: c.arguments,
        };
        Self {
            id: entry.id,
            role: message.role.as_str().to_owned(),
            text: message.text,
            calls: message.calls.into_iter().map(call).collect(),
            call_id: message.call_id,
            failed: message.failed,
            files: entry.files.into_iter().map(|f| f.path).collect(),
            unread,
            created_ms: entry.at_ms,
        }
    }
}

/// How a conversation stands.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum SessionState {
    Idle,
    /// Something was said, and the answer waits for its turn.
    Queued,
    Working,
    /// The person has to decide something; `asks` says what.
    Waiting,
    /// The last answer did not come to its end; `failure` says why.
    Failed,
}

/// What the agent asks before it goes on.
#[derive(Serialize, ToSchema)]
struct AskView {
    /// Answer it with `POST /approvals/{id}`.
    id: String,
    question: String,
    tool: String,
    arguments: serde_json::Value,
    created_ms: i64,
}

impl AskView {
    /// In a conversation every question is about a call.
    fn new(asked: PendingApproval) -> Option<Self> {
        let call = asked.call?;
        Some(Self {
            id: asked.id,
            question: asked.question,
            tool: call.tool,
            arguments: call.arguments,
            created_ms: asked.created_ms,
        })
    }
}

/// A conversation and everything said in it.
#[derive(Serialize, ToSchema)]
struct SessionDetail {
    #[serde(flatten)]
    session: SessionView,
    state: SessionState,
    failure: Option<String>,
    asks: Vec<AskView>,
    messages: Vec<MessageView>,
    /// Pass this to the stream as `after`: it goes on where this leaves off, and begins with what is being written now.
    live: i64,
}

impl SessionDetail {
    fn new(session: SessionRow, talk: Talk) -> Self {
        let Talk {
            said,
            unread,
            doing,
            asks,
        } = talk;
        let (state, failure) = match doing {
            Doing::Nothing => (SessionState::Idle, None),
            Doing::InLine => (SessionState::Queued, None),
            Doing::Working => (SessionState::Working, None),
            Doing::Waiting => (SessionState::Waiting, None),
            Doing::Failed(why) => (SessionState::Failed, Some(why)),
        };
        let live = saved_id(said.last().map_or(0, |entry| entry.seq));
        let said = said.into_iter().map(|e| MessageView::new(e, false));
        let unread = unread.into_iter().map(|e| MessageView::new(e, true));
        Self {
            session: session.into(),
            state,
            failure,
            asks: asks.into_iter().filter_map(AskView::new).collect(),
            messages: said.chain(unread).collect(),
            live,
        }
    }
}

/// What to start a conversation with. Both are optional.
#[derive(Default, Deserialize, ToSchema)]
struct NewSessionBody {
    /// Left out, it is titled by what is first said in it.
    title: Option<String>,
    /// An agent of the workspace to talk to; left out, the plain assistant.
    agent_id: Option<String>,
}

pub(super) fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/sessions", operation_id = "sessions_create", tag = "sessions", params(WorkspacePath), request_body(content = NewSessionBody, description = "Optional."),
    summary = "Start a conversation, with the plain assistant or with an agent of the workspace.",
    responses(
        (status = 201, description = "The new, empty conversation.", body = SessionView),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person belongs to, or the agent is not visible to them.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    m: Member,
    body: Bytes,
) -> Result<(StatusCode, Json<SessionView>)> {
    let new: NewSessionBody = if body.is_empty() {
        NewSessionBody::default()
    } else {
        parse(&body)?
    };
    let title = new.title.unwrap_or_default();
    if title.chars().count() > MAX_TITLE {
        return Err(Error::Invalid(format!(
            "a title is at most {MAX_TITLE} characters"
        )));
    }
    let agent = new.agent_id.unwrap_or_default();
    match agent::check(&app, &m, &agent).await {
        // Whether there is such an agent that is not theirs to see is not told.
        Err(Error::Conflict(_)) => return Err(Error::NotFound),
        checked => checked?,
    }
    let new = NewSession {
        workspace: &m.ws,
        agent: &agent,
        key: None,
        kind: SessionKind::Chat,
        owner: &m.caller.subject,
        title: &title,
    };
    let id = app.sessions.create(&new).await?;
    let made = own(&app, &m, &id).await?;
    Ok((StatusCode::CREATED, Json(made.into())))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/sessions", operation_id = "sessions_list", tag = "sessions", params(WorkspacePath),
    summary = "The person's conversations in the workspace.",
    responses((status = 200, description = "The conversations.", body = SessionList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<SessionList>> {
    let mine = Some(m.caller.subject.as_str());
    let rows = app.sessions.list(&m.ws, SessionKind::Chat, mine).await?;
    Ok(Json(SessionList {
        items: rows.into_iter().map(SessionView::from).collect(),
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/sessions/{id}", operation_id = "sessions_get", tag = "sessions", params(SessionPath),
    summary = "A conversation: everything said in it, including what the tools answered, and how it stands.",
    responses((status = 200, description = "The conversation.", body = SessionDetail), Unauthorized, (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<SessionDetail>> {
    let session = own(&app, &m, &id).await?;
    let talk = app.sessions.talk(&m.ws, &id).await?;
    Ok(Json(SessionDetail::new(session, talk)))
}

/// What to rename a conversation to.
#[derive(Deserialize, ToSchema)]
struct Rename {
    /// The new title: not empty, at most 200 characters.
    title: String,
}

#[utoipa::path(
    patch, path = "/api/v1/workspaces/{ws}/sessions/{id}", operation_id = "sessions_rename", tag = "sessions", params(SessionPath), request_body = Rename,
    summary = "Renames a conversation.",
    responses(
        (status = 204, description = "Renamed."),
        (status = 400, description = "The title is empty or too long.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn rename(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let title = parse::<Rename>(&body)?.title;
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE {
        return Err(Error::Invalid(format!(
            "a title is 1 to {MAX_TITLE} characters"
        )));
    }
    let person = &m.caller.subject;
    if app.sessions.rename(&m.ws, person, &id, title).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/sessions/{id}", operation_id = "sessions_delete", tag = "sessions", params(SessionPath),
    summary = "Deletes a conversation: what was said, and the files it made. The tokens it used stay counted.",
    responses(
        (status = 204, description = "Deleted."),
        Unauthorized,
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It is still being answered; it was told to stop. Ask again.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    match app.sessions.delete(&m.ws, &m.caller.subject, &id).await? {
        Deletion::Done => {
            crate::code::forget(&app, &m.ws, &id).await?;
            Ok(StatusCode::NO_CONTENT)
        }
        Deletion::NotFound => Err(Error::NotFound),
        Deletion::Busy => Err(Error::Conflict(
            "the conversation is still being answered; it was told to stop, ask again".into(),
        )),
    }
}

pub(super) fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/sessions", list)
        .post("/api/v1/workspaces/{ws}/sessions", create)
        .get("/api/v1/workspaces/{ws}/sessions/{id}", get)
        .patch("/api/v1/workspaces/{ws}/sessions/{id}", rename)
        .delete("/api/v1/workspaces/{ws}/sessions/{id}", delete)
}

#[derive(OpenApi)]
#[openapi(paths(create, list, get, rename, delete), components(schemas(Problem)))]
pub(super) struct Doc;
