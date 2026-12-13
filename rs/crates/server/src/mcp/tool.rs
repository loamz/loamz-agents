//! One tool of a remote MCP server, as an agent calls it.

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use loamz_agents_kernel::{Attachment, Tool, ToolError, ToolOutput, ToolSpec};
use loamz_agents_mcp::{Error as McpError, Tool as RemoteTool};
use serde_json::Value;
use std::sync::Arc;

use super::service::Mcp;

pub(crate) struct RunTool {
    pub(super) mcp: Arc<Mcp>,
    pub(super) workspace: String,
    pub(super) connection: String,
    pub(super) name: String,
    pub(super) remote: RemoteTool,
}

#[async_trait]
impl Tool for RunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.clone(),
            description: self.remote.description.clone(),
            parameters: Value::Object(self.remote.input_schema.clone()),
        }
    }

    async fn call(
        &self,
        _: &str,
        args: Value,
    ) -> std::result::Result<loamz_agents_kernel::Answer, ToolError> {
        let Value::Object(args) = args else {
            return Err(ToolError::Failed("tool arguments must be an object".into()));
        };
        let unavailable = || ToolError::Failed("the MCP tool is not available".into());
        let connection = self
            .mcp
            .connections
            .get(&self.workspace, &self.connection)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?;
        let credential = self
            .mcp
            .credential(&connection)
            .await
            .map_err(|_| unavailable())?;
        let reply = self
            .mcp
            .endpoints
            .call(
                &connection.url,
                credential.as_deref(),
                &self.remote.name,
                args,
            )
            .await
            .map_err(|error| match error {
                McpError::NoAnswer => ToolError::NoAnswer,
                error => ToolError::Failed(error.to_string()),
            })?;
        let attachments = reply
            .images
            .into_iter()
            .enumerate()
            .filter_map(|(i, image)| {
                let bytes = STANDARD.decode(image.base64).ok()?;
                Some(Attachment {
                    name: format!("image-{}", i + 1),
                    media_type: image.media_type,
                    bytes: bytes.into(),
                })
            })
            .collect();
        Ok(ToolOutput {
            text: reply.text,
            attachments,
        }
        .into())
    }
}
