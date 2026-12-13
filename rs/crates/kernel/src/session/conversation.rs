//! The durable transcript and the portion of it a turn has in memory.

use serde::{Deserialize, Serialize};

use crate::model::Message;

/// Source of a transcript entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Agent,    // Model response or tool result
    Message,  // User message
    Schedule, // Scheduled run
    Timer,    // Wake-up requested by the agent
    Event,    // Published topic event
    Request,  // Another agent asks this one something
    Reply,    // The answer to something this agent asked another
}

impl Cause {
    const ALL: [(Self, &'static str); 7] = [
        (Self::Agent, "agent"),
        (Self::Message, "message"),
        (Self::Schedule, "schedule"),
        (Self::Timer, "timer"),
        (Self::Event, "event"),
        (Self::Request, "request"),
        (Self::Reply, "reply"),
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(cause, _)| *cause == self)
            .map_or("agent", |(_, text)| text)
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, label)| *label == text)
            .map(|(cause, _)| *cause)
    }
}

/// The host resolves attached files before each turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentFile {
    pub path: String, // Relative to the conversation folder
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>, // Text extracted when the file was sent
}

/// One message in the session transcript.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String, // Stable message ID
    pub seq: i64,   // Sequence number within the session
    pub cause: Cause,
    pub at_ms: i64,
    pub message: Message,
    pub files: Vec<SentFile>,
}

/// Provider token count for the last request and response.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    pub tokens: u64, // Input plus output, zero if unknown
    pub upto: i64,   // Last sequence included in the count
}

/// Session metadata and memory used to prepare a turn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub workspace: String,
    pub agent: String,
    pub owner: String,
    pub pinned: String,  // Agent version retained for pending calls
    pub version: i64,    // Agent version chosen to try out; 0 follows the published one
    pub notes: String,   // Notes written explicitly by the agent
    pub summary: String, // History before the first visible entry
    pub measured: Measured,
}

/// Session metadata and the messages after the most recent summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conversation {
    pub session: Session,
    pub entries: Vec<Entry>,
}
