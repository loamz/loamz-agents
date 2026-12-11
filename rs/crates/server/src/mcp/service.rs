//! What the server does with MCP connections: finds their tools and gives them to a run.

//! MCP connections and the write-only credentials held for them in `OpenBao`.

use loamz_agents_kernel::Tool;
use loamz_agents_mcp::{Endpoints, Tool as RemoteTool, remote_tool_name, tool_name};
use loamz_agents_stores::{Connection, Connections};
use std::sync::Arc;

use super::tool::RunTool;
use super::vault::{OpenBao, SecretStore, setting, vault_unavailable};
use crate::error::{Error, Result};

pub struct Mcp {
    pub connections: Connections,
    pub(super) endpoints: Endpoints,
    secrets: Option<Arc<dyn SecretStore>>,
}

impl Mcp {
    pub fn configured(connections: Connections) -> std::result::Result<Self, String> {
        let hosts = setting("LOAMZ_AGENTS_MCP_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(str::to_owned)
            .collect();
        Ok(Self::new(connections, hosts, OpenBao::configured()?))
    }

    #[must_use]
    pub fn new(
        connections: Connections,
        hosts: Vec<String>,
        secrets: Option<Arc<dyn SecretStore>>,
    ) -> Self {
        Self {
            connections,
            endpoints: Endpoints::new(hosts),
            secrets,
        }
    }

    #[must_use]
    pub fn with_endpoints(
        connections: Connections,
        endpoints: Endpoints,
        secrets: Option<Arc<dyn SecretStore>>,
    ) -> Self {
        Self {
            connections,
            endpoints,
            secrets,
        }
    }

    pub(crate) fn vault(&self) -> Result<&dyn SecretStore> {
        self.secrets.as_deref().ok_or_else(vault_unavailable)
    }

    pub(super) async fn credential(&self, connection: &Connection) -> Result<Option<String>> {
        if connection.secret_ref.is_empty() {
            return Ok(None);
        }
        Ok(Some(self.vault()?.get(&connection.secret_ref).await?))
    }

    pub(super) async fn discover(&self, connection: &Connection) -> Result<Vec<RemoteTool>> {
        let credential = self.credential(connection).await?;
        self.endpoints
            .tools(&connection.url, credential.as_deref())
            .await
            .map_err(|_| Error::Unavailable("the MCP server is not available".into()))
    }

    pub(crate) async fn tool_exists(&self, workspace: &str, qualified: &str) -> Result<bool> {
        let Some((name, tool)) = qualified_name(qualified) else {
            return Ok(false);
        };
        let Some(connection) = self.connections.named(workspace, name).await? else {
            return Ok(false);
        };
        Ok(self
            .discover(&connection)
            .await?
            .iter()
            .any(|t| t.name == tool))
    }

    pub(crate) async fn tools(self: &Arc<Self>, workspace: &str) -> Result<Vec<(String, String)>> {
        let mut tools = Vec::new();
        for connection in self.connections.list(workspace).await? {
            // An unavailable connection has its own test route. Built-in tools remain listed.
            if let Ok(remote) = self.discover(&connection).await {
                tools.extend(
                    remote
                        .into_iter()
                        .map(|t| (format!("mcp.{}.{}", connection.name, t.name), t.description)),
                );
            }
        }
        Ok(tools)
    }

    pub(crate) async fn for_run(
        self: &Arc<Self>,
        workspace: &str,
        names: &[String],
    ) -> Result<Vec<Arc<dyn Tool>>> {
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for connection in self.connections.list(workspace).await? {
            if !names
                .iter()
                .any(|n| qualified_name(n).is_some_and(|(name, _)| name == connection.name))
            {
                continue;
            }
            for remote in self.discover(&connection).await? {
                let name = format!("mcp.{}.{}", connection.name, remote.name);
                if names.contains(&name) {
                    tools.push(Arc::new(RunTool {
                        mcp: self.clone(),
                        workspace: workspace.into(),
                        connection: connection.id.clone(),
                        name,
                        remote,
                    }));
                }
            }
        }
        Ok(tools)
    }
}

pub(crate) fn qualified_name(name: &str) -> Option<(&str, &str)> {
    let (connection, tool) = name.strip_prefix("mcp.")?.split_once('.')?;
    (tool_name(connection) && remote_tool_name(tool)).then_some((connection, tool))
}
