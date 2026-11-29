//! What the loop knows of a model: a request in, a stream of events out. A provider implements `Model`; the loop never names one.

use std::pin::Pin;

use futures_util::Stream;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "system" => Some(Self::System),
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub text: String,
}

impl Message {
    #[must_use]
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
        }
    }
}

/// What one model call asks for.
#[derive(Clone, Debug)]
pub struct ModelRequest {
    pub messages: Vec<Message>,
    /// The most the answer may be, in tokens. The loop always sets one: nothing runs unbounded.
    pub max_output_tokens: u32,
}

/// Tokens a call used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelEvent {
    /// The next piece of the answer's text.
    Delta(String),
    /// The answer is complete.
    Done(Usage),
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ModelError {
    /// The provider refused or failed; the text is safe to show.
    #[error("{0}")]
    Provider(String),
    /// The provider could not be reached or its answer could not be read.
    #[error("{0}")]
    Transport(String),
}

pub type ModelStream = Pin<Box<dyn Stream<Item = Result<ModelEvent, ModelError>> + Send>>;

/// A model that answers a conversation, streaming. One trait for every provider.
pub trait Model: Send + Sync {
    /// The name the provider knows it by, for the record of a run.
    fn name(&self) -> &str;

    /// Starts the call. The stream ends with `Done` or an error.
    fn stream(&self, request: ModelRequest) -> ModelStream;
}
