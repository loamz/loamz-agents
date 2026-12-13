//! An MCP server as something a workspace can be connected to. Its tools are found when an agent needs them, and each call opens the
//! connection again. The operator names the hosts that may be reached; a workspace picks among them.

mod client;
mod tool;

use std::sync::Arc;

use async_trait::async_trait;
use clap::Args;
use loamz_agents_integration::{
    About, ConnectionKind, Error, Link, NewAddress, OpenLink, Result, TurnConnection,
    settings::list,
};
use loamz_agents_kernel::{Tool, ToolSpec};
use serde_json::Value;

pub use client::Endpoints;
use client::RemoteTool;
use tool::McpTool;

static ABOUT: About = About {
    kind: "mcp",
    title: "MCP server",
    address_label: "URL",
    address_hint: "https://mcp.example.com/mcp",
    secret_label: "Credential",
    secret_hint: "A bearer token, if the server asks for one.",
    one_per_workspace: false,
    only_admins_add: false,
    has_parts: false,
};

const MAX_ADDRESS_BYTES: usize = 2048;

#[derive(Args, Default)]
#[command(next_help_heading = "MCP")]
#[group(id = "mcp")] // Two add-ons may not share one: it would be `Settings` for all
pub struct Settings {
    /// The hosts, comma separated, that MCP connections may point at.
    #[arg(long, env = "LOAMZ_AGENTS_MCP_HOSTS")]
    mcp_hosts: Option<String>,
}

impl Settings {
    #[must_use]
    pub fn connection_kind(&self) -> Mcp {
        Mcp::new(Endpoints::new(list(self.mcp_hosts.as_ref())))
    }
}

pub struct Mcp(Arc<Endpoints>);

impl Mcp {
    #[must_use]
    pub fn new(endpoints: Endpoints) -> Self {
        Self(Arc::new(endpoints))
    }

    async fn discover(&self, link: &dyn Link) -> Result<Vec<RemoteTool>> {
        let OpenLink { address, secret } = link.open().await?;
        self.0
            .tools(&address, secret.as_deref())
            .await
            .map_err(|_| Error::Unavailable("the MCP server is not available".into()))
    }
}

#[async_trait]
impl ConnectionKind for Mcp {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    async fn check(&self, new: &NewAddress<'_>) -> Result<String> {
        let refused = || {
            Error::Invalid(
                "use an HTTPS address of an MCP server, without credentials or a query".into(),
            )
        };
        if new.address.len() > MAX_ADDRESS_BYTES {
            return Err(refused());
        }
        let host = reqwest::Url::parse(new.address)
            .ok()
            .and_then(|url| url.domain().map(str::to_owned));
        let url = self.0.parse(new.address).map_err(|_| match host {
            Some(host) if !self.0.allows(&host) => Error::Invalid(format!(
                "this server may not reach {host} yet: its operator has to allow it (LOAMZ_AGENTS_MCP_HOSTS)"
            )),
            _ => refused(),
        })?;
        Ok(url.into())
    }

    async fn offers(&self, link: &dyn Link) -> Result<Vec<ToolSpec>> {
        let spec = |tool: RemoteTool| ToolSpec {
            name: tool.name,
            description: tool.description,
            parameters: Value::Object(tool.input_schema),
        };
        Ok(self.discover(link).await?.into_iter().map(spec).collect())
    }

    async fn tools(
        &self,
        connection: &TurnConnection,
        names: &[&str],
    ) -> Result<Vec<Arc<dyn Tool>>> {
        let link = &connection.link;
        let found = self.discover(link.as_ref()).await?;
        let wanted = found
            .into_iter()
            .filter(|remote| names.contains(&remote.name.as_str()));
        Ok(wanted
            .map(|remote| -> Arc<dyn Tool> {
                Arc::new(McpTool {
                    endpoints: self.0.clone(),
                    link: link.clone(),
                    remote,
                    customer: connection.acting.customer().map(str::to_owned),
                })
            })
            .collect())
    }
}
