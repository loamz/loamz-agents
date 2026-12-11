//! One tool of a remote MCP server, as an agent calls it.

//! MCP connections and the write-only credentials held for them in `OpenBao`.

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use loamz_agents_mcp::Tool as RemoteTool;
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

    async fn call(&self, args: Value) -> std::result::Result<String, ToolError> {
        let Value::Object(args) = args else {
            return Err(ToolError("tool arguments must be an object".into()));
        };
        let unavailable = || ToolError("the MCP tool is not available".into());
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
        self.mcp
            .endpoints
            .call(
                &connection.url,
                credential.as_deref(),
                &self.remote.name,
                args,
            )
            .await
            .map_err(|error| ToolError(error.to_string()))
    }
}
