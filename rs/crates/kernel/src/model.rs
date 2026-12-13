//! What the loop knows of a model: a request in, a stream of events out. A provider implements `Model`; the loop never names one.

use std::{pin::Pin, sync::Arc};

use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::tool::ToolSpec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    /// The answer of a tool the assistant called.
    Tool,
}

impl Role {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "system" => Some(Self::System),
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            "tool" => Some(Self::Tool),
            _ => None,
        }
    }
}

/// A tool the model asked to run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// A picture or a document a model can look at.
#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    /// The MIME type: an image (`image/png`, `image/jpeg`, …) or `application/pdf`.
    pub media_type: String,
    pub bytes: Arc<[u8]>,
}

/// The bytes are a person's file: only their number is ever printed.
impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Attachment({:?}, {}, {} bytes)",
            self.name,
            self.media_type,
            self.bytes.len()
        )
    }
}

/// An answer exactly as the model gave it, with what it thought on the way: sealed, only its provider can read that. The same model gets
/// it back like this and goes on from there. Any other is given the text and the calls.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Original {
    /// Which model said it.
    pub model: String,
    /// In its provider's own format; nothing else looks inside.
    pub items: Vec<Value>,
}

/// What a model thought is not for logs either.
impl std::fmt::Debug for Original {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Original({}, {} items)", self.model, self.items.len())
    }
}

/// One thing in a conversation. An assistant message may carry the tool calls it made; a tool message says which call it answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<ToolCall>,
    /// For a tool message: the id of the call it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    /// For a tool message: the call did not succeed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
    /// What the model is shown with the text: what a person attached, or what a tool gave back. Not part of the record: the bytes
    /// stay in the file they came from.
    #[serde(skip)]
    pub attachments: Vec<Attachment>,
    /// For an assistant message: what it was, where the text and the calls do not say it all.
    #[serde(skip)]
    pub original: Option<Original>,
}

impl Message {
    #[must_use]
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
            calls: Vec::new(),
            call_id: None,
            failed: false,
            attachments: Vec::new(),
            original: None,
        }
    }

    #[must_use]
    pub fn assistant(text: impl Into<String>, calls: Vec<ToolCall>) -> Self {
        Self {
            role: Role::Assistant,
            text: text.into(),
            calls,
            call_id: None,
            failed: false,
            attachments: Vec::new(),
            original: None,
        }
    }

    #[must_use]
    pub fn tool(call_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            text: text.into(),
            calls: Vec::new(),
            call_id: Some(call_id.into()),
            failed: false,
            attachments: Vec::new(),
            original: None,
        }
    }
}

/// What one model call asks for.
#[derive(Clone, Debug)]
pub struct ModelRequest {
    /// Which conversation it belongs to, or nothing. Its requests begin alike, and a provider that knows they belong together need not
    /// read that beginning again.
    pub conversation: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    /// The most the answer may be, in tokens. The loop always sets one: nothing runs unbounded.
    pub max_output_tokens: u32,
}

/// Tokens a call used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The part of the input that the provider still had from an earlier request. It costs a fraction of the rest.
    pub cached_tokens: u64,
}

impl Usage {
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self {
            input_tokens: self.input_tokens + other.input_tokens,
            output_tokens: self.output_tokens + other.output_tokens,
            cached_tokens: self.cached_tokens + other.cached_tokens,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelEvent {
    /// The next piece of the answer's text.
    Delta(String),
    /// The model asks for a tool; its arguments are complete.
    Call(ToolCall),
    /// The whole answer as it was, when there is more to it than its text and calls. It comes right before the end.
    Original(Original),
    /// The model has finished this turn.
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
