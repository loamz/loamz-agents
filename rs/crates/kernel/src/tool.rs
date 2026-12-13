//! A tool an agent may call: a name the model sees, a JSON schema for its arguments, what it does, and how to go on when nobody
//! knows whether it did. A tool is built for one turn and holds whatever it needs (the person's credentials, a connection); the loop
//! knows none of that.

use async_trait::async_trait;
use serde::Serialize;
use serde_json::Value;

use crate::model::Attachment;

/// What the model is told about a tool.
#[derive(Clone, Debug, Serialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// A JSON schema (an object) for the arguments.
    pub parameters: Value,
}

/// What to do about a call that was under way when its server was lost, or that never answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// It only reads: run it again. Such calls may run side by side.
    Retry,
    /// The other side knows the operation's id and drops repeats: run it again under the same id.
    RetrySameId,
    /// The other side can say what became of the operation.
    Check,
    /// Nobody can know: a person decides.
    Ask,
    /// What it worked on was in memory and is gone: tell the agent.
    Interpreter,
}

impl Recovery {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Retry, "retry"),
        (Self::RetrySameId, "retry_same_id"),
        (Self::Check, "check"),
        (Self::Ask, "ask"),
        (Self::Interpreter, "interpreter"),
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(r, _)| *r == self)
            .map_or("ask", |(_, text)| text)
    }

    /// What is not known is the careful one.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        Self::ALL
            .iter()
            .find(|(_, t)| *t == text)
            .map_or(Self::Ask, |(r, _)| *r)
    }
}

/// Whether a person has to agree before it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    Never,
    Always,
    /// When the agent is set to ask first.
    ByPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub recovery: Recovery,
    pub approval: Approval,
}

impl Rules {
    /// For what only reads.
    pub const READ: Self = Self {
        recovery: Recovery::Retry,
        approval: Approval::Never,
    };
}

/// A tool that says nothing about itself may do anything.
impl Default for Rules {
    fn default() -> Self {
        Self {
            recovery: Recovery::Ask,
            approval: Approval::ByPolicy,
        }
    }
}

/// Why a tool call did not give an answer.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ToolError {
    /// It did not happen, and why. The text goes back to the model, so it must be safe to show.
    #[error("{0}")]
    Failed(String),
    /// It was asked for and no answer came: it may have happened. What is done about it is the tool's `Recovery`.
    #[error("the tool did not answer")]
    NoAnswer,
}

/// What a tool gave back: text for the model (JSON is fine), and any pictures or documents it should look at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub attachments: Vec<Attachment>,
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self {
            text,
            attachments: Vec::new(),
        }
    }
}

/// A wake-up an agent sets for itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Later {
    pub in_ms: i64,
    /// What it wants to be told then.
    pub body: String,
}

/// What a call gives: an answer, and changes to the session that are saved together with it, or not at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub output: ToolOutput,
    pub wake: Option<Later>,
    /// The agent's notes from now on.
    pub notes: Option<String>,
}

impl From<ToolOutput> for Answer {
    fn from(output: ToolOutput) -> Self {
        Self {
            output,
            wake: None,
            notes: None,
        }
    }
}

impl From<String> for Answer {
    fn from(text: String) -> Self {
        ToolOutput::from(text).into()
    }
}

/// What became of an operation, as the other side tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Happened(Answer),
    DidNotHappen,
    Unknown,
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;

    fn rules(&self) -> Rules {
        Rules::default()
    }

    /// Runs the tool. `operation` stays the same when the same call is run again.
    async fn call(&self, operation: &str, arguments: Value) -> Result<Answer, ToolError>;

    /// What became of a call that never answered; only asked of a tool whose recovery is `Check`.
    async fn outcome(&self, _operation: &str) -> Result<Outcome, ToolError> {
        Ok(Outcome::Unknown)
    }
}
