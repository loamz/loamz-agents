//! What an agent's session is made of, kept in three parts that are never mixed up: what has to happen next (`ExecState`), what was
//! said (`Entry`), and what the model is shown of it (`context`). And the one way to change it: a step, saved whole or not at all.

use async_trait::async_trait;
use loamz_agents_runtime::{End, Owned, State, TaskError};
use serde::{Deserialize, Serialize};

use crate::{
    model::{Message, Original, ToolCall, Usage},
    next::Todo,
    tool::{Later, Recovery, ToolOutput},
};

/// Where something in the conversation came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The agent itself, or a tool it called.
    Agent,
    /// Somebody wrote it.
    Message,
    /// It is time, by a schedule.
    Schedule,
    /// It is time, as the agent had asked for.
    Timer,
    /// Something happened on a topic.
    Event,
}

impl Cause {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Agent, "agent"),
        (Self::Message, "message"),
        (Self::Schedule, "schedule"),
        (Self::Timer, "timer"),
        (Self::Event, "event"),
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(c, _)| *c == self)
            .map_or("agent", |(_, text)| text)
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, t)| *t == text).map(|(c, _)| *c)
    }
}

/// A file that came with a message. The kernel does not know where files are: whoever prepares the agent attaches them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentFile {
    /// Its path in the conversation's folder.
    pub path: String,
    /// What the model reads of a file it cannot take as it is, read once when it was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// One thing in the conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Stays the same from when it was sent.
    pub id: String,
    /// Its place. Goes up by one.
    pub seq: i64,
    pub cause: Cause,
    pub at_ms: i64,
    pub message: Message,
    pub files: Vec<SentFile>,
}

/// How long the conversation is for the model, as its provider counted it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    /// The last request and its answer. Zero when nobody has counted.
    pub tokens: u64,
    /// The place of that answer: what came later is not counted.
    pub upto: i64,
}

/// The facts of a session that a turn needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub workspace: String,
    pub agent: String,
    pub owner: String,
    /// The version of the agent that worked here last.
    pub pinned: String,
    /// What the agent wrote down for itself.
    pub notes: String,
    /// What was said before the first entry that is still shown to the model.
    pub summary: String,
    pub measured: Measured,
}

/// A session as a turn finds it: the facts, and what was said since the summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conversation {
    pub session: Session,
    pub entries: Vec<Entry>,
}

/// How a tool call stands. Once it has been answered it is no longer open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The model asked for it.
    Asked,
    /// A person has to agree first.
    Approval,
    Approved,
    Refused,
    /// Under way; or left like this by a server that was lost.
    Started,
    /// It may have happened. A person says whether to run it again.
    Unsure,
}

impl Standing {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Asked, "asked"),
        (Self::Approval, "approval"),
        (Self::Approved, "approved"),
        (Self::Refused, "refused"),
        (Self::Started, "started"),
        (Self::Unsure, "unsure"),
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(s, _)| *s == self)
            .map_or("unsure", |(_, text)| text)
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, t)| *t == text).map(|(s, _)| *s)
    }

    /// Whether it is a person's turn.
    #[must_use]
    pub const fn waits(self) -> bool {
        matches!(self, Self::Approval | Self::Unsure)
    }
}

/// A tool call, exactly: what is run is what is written here, however long ago it was asked or approved.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    /// Stays the same for life; tools that can, use it to recognise a repeat.
    pub id: String,
    pub call: ToolCall,
    pub standing: Standing,
    pub recovery: Recovery,
    /// The tool as it was when it was asked for, and as whom it runs: if either has changed, an approval no longer holds.
    pub tool_hash: String,
    /// How often it was started.
    pub tries: i64,
}

/// What the model has not reacted to yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unread {
    #[default]
    Nothing,
    /// Answers to its own calls.
    Answers,
    /// Something from outside: a person, a schedule, an event.
    News,
}

/// What has to happen next is decided from this alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExecState {
    pub unread: Unread,
    /// The calls that are not answered yet, in the order they were asked for.
    pub open: Vec<Operation>,
}

/// The answer to one call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub operation: String,
    pub call_id: String,
    /// Its text is saved. Pictures and documents are shown to the model in this turn and stay in the file they came from.
    pub output: ToolOutput,
    pub failed: bool,
    pub wake: Option<Later>,
    pub notes: Option<String>,
}

impl Answered {
    /// As it stands in the conversation. A failure is said plainly, so that the model does not report it as done.
    #[must_use]
    pub fn message(&self) -> Message {
        let text = &self.output.text;
        let mut message = if self.failed {
            Message::tool(self.call_id.clone(), format!("Error: {text}"))
        } else {
            Message::tool(self.call_id.clone(), text.clone())
        };
        message.failed = self.failed;
        message.attachments.clone_from(&self.output.attachments);
        message
    }
}

/// What a turn saves in one go.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Nothing of its own; only to see how things stand.
    Look,
    /// The model answered, and perhaps asked for tools.
    Said {
        text: String,
        operations: Vec<Operation>,
        original: Option<Original>,
        usage: Usage,
        pinned: String,
    },
    Answered(Vec<Answered>),
    /// A person has to decide about this call; the standing says which question it is.
    Ask(Operation),
    /// What was said up to and including `upto` is now told by this.
    Summary {
        text: String,
        upto: i64,
        usage: Usage,
    },
}

/// What a step led to.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    /// What came in from outside since the last step, now part of the conversation.
    pub taken: Vec<Entry>,
    /// The place of the newest thing in the conversation.
    pub position: i64,
    pub then: Then,
}

impl Saved {
    /// The place of what came before the things it took in.
    pub(crate) fn before(&self) -> i64 {
        let new = i64::try_from(self.taken.len()).unwrap_or(i64::MAX);
        self.position.saturating_sub(new)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Go(Todo),
    /// Somebody asked for it to stop: close it.
    Stop,
    /// The turn is over, and closed in the same save.
    Over {
        state: State,
        reason: String,
    },
}

/// A turn that was cut short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed {
    pub state: State,
    /// The place of the newest thing in the conversation.
    pub position: i64,
}

/// Where sessions are kept. Everything a turn changes goes through here, and only while its server holds the task: otherwise
/// nothing is saved and the answer is `Lost`.
#[async_trait]
pub trait SessionStore: Send + Sync + 'static {
    async fn conversation(&self, session: &str) -> Result<Conversation, TaskError>;

    /// Saves a step and, in the same transaction, takes in what came from outside, decides what is next, and closes the turn when
    /// that is nothing. `reserve` is what the next call of the model may cost, in tokens; it counts against the budget meanwhile.
    async fn save(&self, owned: &Owned, step: &Step, reserve: i64) -> Result<Saved, TaskError>;

    /// Writes down that a call is about to be made. `false` when somebody asked for the turn to stop: do not make it.
    async fn start(&self, owned: &Owned, operation: &str) -> Result<bool, TaskError>;

    /// Closes a turn that did not come to its own end, keeping what the model had said so far. Calls that were not made never will
    /// be; those that wait for a person go on waiting.
    async fn close(&self, owned: &Owned, end: &End, said: &str) -> Result<Closed, TaskError>;
}
