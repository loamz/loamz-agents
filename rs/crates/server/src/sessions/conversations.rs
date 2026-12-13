//! The HTTP side of sessions: conversations with a person, and always-on agents. Start one, list them, read one, change and delete.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_kernel::Entry;
use loamz_agents_runtime::saved_id;
use loamz_agents_stores::{
    AlwaysOn, AlwaysOnChange, Deletion, Doing, NewSession, PendingApproval, SessionKind,
    SessionRow, Talk,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{
    SessionPath,
    access::{Need, reachable},
    agent,
    always_on::{self, AlwaysOnView, AudienceView},
};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::{Member, Standing},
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

/// Whose a session is.
#[derive(Clone, Copy, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum SessionKindView {
    #[default]
    Chat, // A person's conversation
    AlwaysOn, // An agent that works by itself
}

/// A conversation with an agent, or an always-on agent.
#[derive(Serialize, ToSchema)]
struct SessionView {
    id: String,
    kind: SessionKindView,
    /// A conversation is called by what was first said in it, until it is renamed; an always-on agent by its name.
    title: String,
    /// The agent it talks to; empty for the plain assistant.
    agent_id: String,
    /// For an always-on agent: how it is set up.
    #[serde(skip_serializing_if = "Option::is_none")]
    always_on: Option<AlwaysOnView>,
    created_ms: i64,
    updated_ms: i64,
}

impl SessionView {
    fn new(row: SessionRow, always_on: Option<&AlwaysOn>) -> Self {
        let kind = match row.kind {
            SessionKind::AlwaysOn => SessionKindView::AlwaysOn,
            SessionKind::Chat | SessionKind::Step => SessionKindView::Chat,
        };
        Self {
            id: row.id,
            kind,
            title: row.title,
            agent_id: row.agent,
            always_on: always_on.map(AlwaysOnView::from),
            created_ms: row.created_ms,
            updated_ms: row.updated_ms,
        }
    }
}

impl From<SessionRow> for SessionView {
    fn from(row: SessionRow) -> Self {
        Self::new(row, None)
    }
}

impl From<&AlwaysOn> for SessionView {
    fn from(agent: &AlwaysOn) -> Self {
        let row = SessionRow {
            id: agent.id.clone(),
            agent: agent.agent.clone(),
            key: String::new(),
            kind: SessionKind::AlwaysOn,
            owner: agent.owner.clone(),
            title: agent.title.clone(),
            created_ms: agent.created_ms,
            updated_ms: agent.updated_ms,
        };
        Self::new(row, Some(agent))
    }
}

#[derive(Serialize, ToSchema)]
struct SessionList {
    /// The person's conversations, the one touched last first; or the always-on agents they may reach, by name.
    items: Vec<SessionView>,
}

/// Which sessions to list.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct KindFilter {
    /// `chat` (the default) or `always_on`.
    kind: Option<SessionKindView>,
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
    fn new(session: SessionView, talk: Talk) -> Self {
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
            session,
            state,
            failure,
            asks: asks.into_iter().filter_map(AskView::new).collect(),
            messages: said.chain(unread).collect(),
            live,
        }
    }
}

/// What to start a session with. For a conversation everything is optional; an always-on agent needs an agent and a title.
#[derive(Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewSessionBody {
    /// `chat` (the default) or `always_on`.
    kind: Option<SessionKindView>,
    /// A conversation left without one is titled by what is first said in it. An always-on agent is called by it.
    title: Option<String>,
    /// An agent of the workspace to talk to; left out, the plain assistant.
    agent_id: Option<String>,
    /// For an always-on agent: who may reach it. Left out, its owner and the admins.
    audience: Option<AudienceView>,
}

pub(super) fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/sessions", operation_id = "sessions_create", tag = "sessions", params(WorkspacePath), request_body(content = NewSessionBody, description = "Optional."),
    summary = "Start a conversation, with the plain assistant or with an agent of the workspace; or make an always-on agent.",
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
    if matches!(new.kind, Some(SessionKindView::AlwaysOn)) {
        let id = always_on::create(&app, &m, &title, &agent, new.audience).await?;
        let made = reachable(&app, &m, &id, Need::Read).await?;
        let view = SessionView::new(made.session, made.always_on.as_ref());
        return Ok((StatusCode::CREATED, Json(view)));
    }
    if new.audience.is_some() {
        return Err(Error::Invalid(
            "only an always-on agent has an audience".into(),
        ));
    }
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
    let made = reachable(&app, &m, &id, Need::Read).await?;
    Ok((StatusCode::CREATED, Json(made.session.into())))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/sessions", operation_id = "sessions_list", tag = "sessions", params(WorkspacePath, KindFilter),
    summary = "The person's conversations in the workspace, or the always-on agents they may reach.",
    responses((status = 200, description = "The conversations.", body = SessionList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(
    State(app): State<Shared>,
    m: Member,
    Query(filter): Query<KindFilter>,
) -> Result<Json<SessionList>> {
    let items = match filter.kind.unwrap_or_default() {
        SessionKindView::Chat => {
            let mine = Some(m.caller.subject.as_str());
            let rows = app.sessions.list(&m.ws, SessionKind::Chat, mine).await?;
            rows.into_iter().map(SessionView::from).collect()
        }
        SessionKindView::AlwaysOn => {
            let agents = always_on::visible(&app, &m).await?;
            agents.iter().map(SessionView::from).collect()
        }
    };
    Ok(Json(SessionList { items }))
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
    let reached = reachable(&app, &m, &id, Need::Read).await?;
    let view = SessionView::new(reached.session, reached.always_on.as_ref());
    let talk = app.sessions.talk(&m.ws, &id).await?;
    Ok(Json(SessionDetail::new(view, talk)))
}

/// What to change; what is left out stays. A conversation has only a title.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct SessionChange {
    /// Not empty, at most 200 characters.
    title: Option<String>,
    /// Always-on agents only.
    audience: Option<AudienceView>,
    /// Always-on agents only: switched off, nothing wakes it and the answer under way stops.
    paused: Option<bool>,
}

#[utoipa::path(
    patch, path = "/api/v1/workspaces/{ws}/sessions/{id}", operation_id = "sessions_update", tag = "sessions", params(SessionPath), request_body = SessionChange,
    summary = "Rename a conversation, or change an always-on agent: its name, audience, and whether it is switched on.",
    description = "An always-on agent is changed by its owner and the admins. When anyone but an admin changes who may reach it, its tools are taken back until an admin allows them again.",
    responses(
        (status = 204, description = "Changed."),
        (status = 400, description = "The title is empty or too long, or a conversation was given more than a title.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not the person's to change, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn update(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let change = parse::<SessionChange>(&body)?;
    let title = change.title.as_deref().map(str::trim);
    if title.is_some_and(|t| t.is_empty() || t.chars().count() > MAX_TITLE) {
        return Err(Error::Invalid(format!(
            "a title is 1 to {MAX_TITLE} characters"
        )));
    }
    let reached = reachable(&app, &m, &id, Need::Manage).await?;
    let person = &m.caller.subject;
    let changed = if let Some(agent) = &reached.always_on {
        let audience = change.audience.map(Into::into);
        // An admin let its tools read data for the people it had then. Who else may reach it is an admin's decision too.
        let audience_changes = audience.is_some_and(|new| new != agent.audience);
        if audience_changes && agent.approved_version > 0 && m.standing != Standing::Admin {
            app.sessions.approve_tools(&m.ws, &id, 0, person).await?;
        }
        let settings = AlwaysOnChange {
            title,
            audience,
            paused: change.paused,
        };
        app.sessions
            .change_always_on(&m.ws, &id, &settings, person)
            .await?
    } else {
        if change.audience.is_some() || change.paused.is_some() {
            return Err(Error::Invalid("a conversation has only a title".into()));
        }
        let Some(title) = title else {
            return Ok(StatusCode::NO_CONTENT);
        };
        app.sessions.rename(&m.ws, person, &id, title).await?
    };
    if changed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/sessions/{id}", operation_id = "sessions_delete", tag = "sessions", params(SessionPath),
    summary = "Deletes a conversation or an always-on agent: what was said, its triggers, and the files it made. The tokens it used stay counted.",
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
    let reached = reachable(&app, &m, &id, Need::Manage).await?;
    let person = &m.caller.subject;
    let deleted = if reached.always_on.is_some() {
        app.sessions.delete_always_on(&m.ws, &id, person).await?
    } else {
        app.sessions.delete(&m.ws, person, &id).await?
    };
    match deleted {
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
        .patch("/api/v1/workspaces/{ws}/sessions/{id}", update)
        .delete("/api/v1/workspaces/{ws}/sessions/{id}", delete)
}

#[derive(OpenApi)]
#[openapi(paths(create, list, get, update, delete), components(schemas(Problem)))]
pub(super) struct Doc;
