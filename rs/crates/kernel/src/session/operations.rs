//! Outstanding tool calls survive both history compaction and worker restarts.

use crate::{
    model::{Message, ToolCall},
    tool::{AgentRequest, Later, Recovery, ToolOutput},
};

/// Status of an outstanding operation. A result removes it from the open list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Asked,    // Ready to run without approval
    Approval, // Waiting for initial approval
    Approved, // Authorized to run
    Refused,  // User declined the call or retry
    Started,  // Dispatched or about to be dispatched
    Unsure,   // Outcome unknown, waiting for permission to retry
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
            .find(|(status, _)| *status == self)
            .map_or("unsure", |(_, text)| text)
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, label)| *label == text)
            .map(|(status, _)| *status)
    }

    /// Whether dispatch requires a human decision.
    #[must_use]
    pub const fn waits(self) -> bool {
        matches!(self, Self::Approval | Self::Unsure)
    }
}

/// The saved call, including the exact arguments a user approved.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    pub id: String, // Stable across retries
    pub call: ToolCall,
    pub standing: Standing,
    pub recovery: Recovery,
    pub tool_hash: String, // Fingerprint of tool, rules and identity
    pub tries: i64,        // Recorded starts
}

/// Input received since the last model response. External input takes priority over tool results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unread {
    #[default]
    Nothing, // No new input
    Answers, // Tool results only
    News,    // New message, schedule, timer or event
}

/// The complete input to [`crate::next()`]. Summaries cannot change this state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExecState {
    pub unread: Unread,
    pub open: Vec<Operation>, // Unanswered calls in request order
}

/// A tool result linked to both the saved operation and the model request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub operation: String,  // Kernel operation ID
    pub call_id: String,    // Provider call ID
    pub output: ToolOutput, // Attachments live only for this turn
    pub failed: bool,
    pub wake: Option<Later>,
    pub notes: Option<String>,
    pub request: Option<AgentRequest>,
}

impl Answered {
    /// Mark failures explicitly so the model can distinguish them from successful results.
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
