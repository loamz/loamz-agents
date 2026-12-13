//! One tool of an MCP server, as an agent calls it.

use std::sync::Arc;

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use loamz_agents_integration::Link;
use loamz_agents_kernel::{Answer, Attachment, Tool, ToolError, ToolOutput, ToolSpec};
use serde_json::Value;

use crate::client::{Endpoints, Error as McpError, Image, RemoteTool};

pub(crate) struct McpTool {
    pub endpoints: Arc<Endpoints>,
    pub link: Arc<dyn Link>,
    pub remote: RemoteTool,
    /// The deployment's customer this turn answers, if any.
    pub customer: Option<String>,
}

/// A picture that cannot be decoded is left out: the text still says what the tool did.
fn attachment(number: usize, image: &Image) -> Option<Attachment> {
    let bytes = STANDARD.decode(&image.base64).ok()?;
    Some(Attachment {
        name: format!("image-{number}"),
        media_type: image.media_type.clone(),
        bytes: bytes.into(),
    })
}

#[async_trait]
impl Tool for McpTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.link.tool_name(&self.remote.name),
            description: self.remote.description.clone(),
            parameters: Value::Object(self.remote.input_schema.clone()),
        }
    }

    async fn call(&self, _operation: &str, arguments: Value) -> Result<Answer, ToolError> {
        let Value::Object(arguments) = arguments else {
            return Err(ToolError::Failed("tool arguments must be an object".into()));
        };
        let connection = self
            .link
            .open()
            .await
            .map_err(|_| ToolError::Failed("the MCP tool is not available".into()))?;

        let secret = connection.secret.as_deref();
        let reply = self
            .endpoints
            .call(
                &connection.address,
                (secret, self.customer.as_deref()),
                &self.remote.name,
                arguments,
            )
            .await
            .map_err(|error| match error {
                McpError::NoAnswer => ToolError::NoAnswer, // It may have done what it was asked
                known => ToolError::Failed(known.to_string()),
            })?;

        let images = reply.images.iter().enumerate();
        Ok(ToolOutput {
            attachments: images
                .filter_map(|(index, image)| attachment(index + 1, image))
                .collect(),
            text: reply.text,
        }
        .into())
    }
}
