//! Public tool contracts. The registry binds approvals to specific tools and
//! identities. Dispatch handles timeouts and results without deciding retries.

pub(crate) mod builtins;
mod dispatch;
mod registry;

pub(crate) use dispatch::{CallStatus, request_retry_approval, skipped_call};
pub(crate) use registry::ToolRegistry;

use async_trait::async_trait;
use serde::Serialize;
use serde_json::Value;

use crate::model::Attachment;

/// What the model is told about a tool.
#[derive(Clone, Debug, Serialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value, // JSON schema for the arguments
}

/// Policy for an interrupted or unanswered tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    Retry,       // Safe to repeat and run alongside other reads
    RetrySameId, // Retry with the same ID for deduplication
    Check,       // Look up the outcome before retrying
    Ask,         // Require a human decision
    Interpreter, // Report the lost Python state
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
            .find(|(policy, _)| *policy == self)
            .map_or("ask", |(_, text)| text)
    }

    /// Unknown policies require a human decision.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        Self::ALL
            .iter()
            .find(|(_, label)| *label == text)
            .map_or(Self::Ask, |(policy, _)| *policy)
    }
}

/// Whether a person has to agree before it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    Never,
    Always,
    ByPolicy, // Follow the agent's ask_first setting
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub recovery: Recovery,
    pub approval: Approval,
}

impl Rules {
    /// Read-only operations can be replayed without confirmation.
    pub const READ: Self = Self {
        recovery: Recovery::Retry,
        approval: Approval::Never,
    };
}

/// Treat tools without an explicit recovery policy as potentially irreversible.
impl Default for Rules {
    fn default() -> Self {
        Self {
            recovery: Recovery::Ask,
            approval: Approval::ByPolicy,
        }
    }
}

/// A missing response cannot rule out a side effect.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ToolError {
    #[error("{0}")]
    Failed(String), // Definitive failure with a model-safe reason
    #[error("the tool did not answer")]
    NoAnswer, // Unknown outcome, apply the recovery policy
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
    pub body: String, // Message delivered on wake-up
}

/// A question for another agent's session. Its answer comes back to this session as a message of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRequest {
    pub session: String, // The session that is asked
    pub text: String,
}

/// A tool result and any session changes that must be committed with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub output: ToolOutput,
    pub wake: Option<Later>,
    pub notes: Option<String>,         // Replacement session notes
    pub request: Option<AgentRequest>, // Sent in the same transaction as the answer
}

impl From<ToolOutput> for Answer {
    fn from(output: ToolOutput) -> Self {
        Self {
            output,
            wake: None,
            notes: None,
            request: None,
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

    /// Look up an uncertain result for [`Recovery::Check`].
    async fn outcome(&self, _operation: &str) -> Result<Outcome, ToolError> {
        Ok(Outcome::Unknown)
    }
}

#[cfg(test)]
mod tests;
