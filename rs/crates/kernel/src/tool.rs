//! A tool an agent may call: a name the model sees, a JSON schema for its arguments, and what it does. A tool is built for one run
//! and holds whatever it needs (the person's credentials, a connection); the loop knows none of that.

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

/// Why a tool call did not give an answer. The text goes back to the model, so it must be safe to show.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct ToolError(pub String);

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

#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;

    /// Runs the tool.
    async fn call(&self, arguments: Value) -> Result<ToolOutput, ToolError>;
}
