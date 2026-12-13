//! Public transcript, queued messages and approval prompts for the session API.

use super::{access::session_row, always_on::AlwaysOnView};
use loamz_agents_kernel::Entry;
use loamz_agents_runtime::saved_id;
use loamz_agents_stores::{AlwaysOn, Doing, PendingApproval, SessionKind, SessionRow, Talk};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Whose a session is.
#[derive(Clone, Copy, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum SessionKindView {
    #[default]
    Chat, // A person's conversation
    AlwaysOn, // An agent that works by itself
}

/// A conversation with an agent, or an always-on agent.
#[derive(Serialize, ToSchema)]
pub(super) struct SessionView {
    id: String,
    kind: SessionKindView,
    /// A conversation is called by what was first said in it, until it is renamed; an always-on agent by its name.
    title: String,
    /// The agent it talks to; empty for the plain assistant.
    agent_id: String,
    /// For an always-on agent: how it is set up.
    #[serde(skip_serializing_if = "Option::is_none")]
    always_on: Option<AlwaysOnView>,
    /// The version of the agent this conversation tries out; left out when it follows the published one.
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<i64>,
    created_ms: i64,
    updated_ms: i64,
}

impl SessionView {
    pub(super) fn new(row: SessionRow, always_on: Option<&AlwaysOn>) -> Self {
        let kind = match row.kind {
            SessionKind::AlwaysOn => SessionKindView::AlwaysOn,
            SessionKind::Chat | SessionKind::Step | SessionKind::App => SessionKindView::Chat,
        };
        Self {
            id: row.id,
            kind,
            title: row.title,
            agent_id: row.agent,
            always_on: always_on.map(AlwaysOnView::from),
            version: (row.version > 0).then_some(row.version),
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
        let row = session_row(agent);
        Self::new(row, Some(agent))
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct SessionList {
    /// The person's conversations, the one touched last first; or the always-on agents they may reach, by name.
    pub(super) items: Vec<SessionView>,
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
        let tool_call = |call: loamz_agents_kernel::ToolCall| ToolCallView {
            id: call.id,
            name: call.name,
            arguments: call.arguments,
        };
        Self {
            id: entry.id,
            role: message.role.as_str().to_owned(),
            text: message.text,
            calls: message.calls.into_iter().map(tool_call).collect(),
            call_id: message.call_id,
            failed: message.failed,
            files: entry.files.into_iter().map(|file| file.path).collect(),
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
pub(super) struct SessionDetail {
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
    pub(super) fn new(session: SessionView, talk: Talk) -> Self {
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
        let said = said.into_iter().map(|entry| MessageView::new(entry, false));
        let unread = unread
            .into_iter()
            .map(|entry| MessageView::new(entry, true));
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
