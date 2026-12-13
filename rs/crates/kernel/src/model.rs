//! Provider-independent messages, requests and streaming events.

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
    Tool, // Result of an assistant tool call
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
    pub media_type: String, // Image or PDF MIME type
    pub bytes: Arc<[u8]>,
}

/// Keep file contents out of logs.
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

/// Provider response including sealed reasoning. Other models receive only text and tool calls.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Original {
    pub model: String,     // Only this model can replay the original
    pub items: Vec<Value>, // Opaque provider data
}

/// Keep opaque provider data out of logs.
impl std::fmt::Debug for Original {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Original({}, {} items)", self.model, self.items.len())
    }
}

/// A message in the conversation. Attachments and provider data are handled separately from the serialized text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>, // ID of the call this result answers
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool, // Tool execution failed
    #[serde(skip)]
    pub attachments: Vec<Attachment>, // Loaded for this turn only
    #[serde(skip)]
    pub original: Option<Original>, // Provider data for replay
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
            calls,
            ..Self::new(Role::Assistant, text)
        }
    }

    #[must_use]
    pub fn tool(call_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            call_id: Some(call_id.into()),
            ..Self::new(Role::Tool, text)
        }
    }
}

/// Input to one model call.
#[derive(Clone, Debug)]
pub struct ModelRequest {
    pub conversation: String, // Cache key, empty for memory updates
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub max_output_tokens: u32, // Required response limit
}

/// Tokens a call used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64, // Subset of input_tokens served from cache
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

/// One provider stream ends with `Done` or an error.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelEvent {
    Delta(String),      // Incremental text
    Call(ToolCall),     // Tool call with complete arguments
    Original(Original), // Provider response for replay
    Done(Usage),        // Final token counts
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ModelError {
    #[error("{0}")]
    Provider(String), // Provider refusal or model-safe failure
    #[error("{0}")]
    Transport(String), // Connection or decoding failure
}

pub type ModelStream = Pin<Box<dyn Stream<Item = Result<ModelEvent, ModelError>> + Send>>;

/// A model that answers a conversation, streaming. One trait for every provider.
pub trait Model: Send + Sync {
    /// The name the provider knows it by, for the record of a run.
    fn name(&self) -> &str;

    /// Starts the call. The stream ends with `Done` or an error.
    fn stream(&self, request: ModelRequest) -> ModelStream;
}
