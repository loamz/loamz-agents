//! The server with Loamz Data, which decides who may see what: workspaces and members are Data's, agents read its tables and
//! volumes as the person they act for, and its events start workflows.

mod client;
mod files;
mod tools;

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_kernel::Tool;
use loamz_agents_stores::Identities;
use serde::Deserialize;
use serde_json::Value;

use super::{Catalog, Credential, EventSource, Events, Platform, Scope};
use crate::{
    auth::Caller,
    error::{Error, Result},
    files::Files,
    mcp::Mcp,
    member::Standing,
};
pub use client::{Data, Exchange};
pub use tools::TOOLS;

pub struct LoamzData {
    data: Arc<Data>,
    /// Which workspaces have given their workflows an identity.
    identities: Identities,
    /// Holds the vault those identities' tokens are kept in.
    mcp: Arc<Mcp>,
}

impl LoamzData {
    #[must_use]
    pub fn new(data: Data, identities: Identities, mcp: Arc<Mcp>) -> Self {
        Self {
            data: Arc::new(data),
            identities,
            mcp,
        }
    }
}

#[async_trait]
impl Platform for LoamzData {
    async fn standing(&self, who: &Caller, workspace: &str) -> Result<Option<Standing>> {
        self.data
            .standing(&who.subject, &who.token, workspace)
            .await
    }

    async fn act_for(&self, who: &Caller) -> Result<Credential> {
        self.data.token_for(&who.token).await.map(Credential::new)
    }

    async fn act_for_workflow(&self, workspace: &str) -> Result<Option<Credential>> {
        let Some(reference) = self.identities.get(workspace).await? else {
            return Ok(None);
        };
        let token = self.mcp.vault()?.get(&reference).await?;
        Ok(Some(Credential::new(token)))
    }

    /// Data says whether the token is good and is this workspace's.
    async fn check_workflow_identity(&self, workspace: &str, token: &str) -> Result<()> {
        self.data
            .get(token, &format!("/api/v1/workspaces/{workspace}"), &[])
            .await
            .map(drop)
            .map_err(|_| {
                Error::Invalid("Data does not accept that token for this workspace".into())
            })
    }

    fn files(&self) -> Option<Arc<dyn Files>> {
        Some(self.data.clone())
    }

    /// Data answers "not found" also when it may not be read, by the person or by this application acting for them.
    fn volume_missing(&self) -> Error {
        Error::Invalid(
            "the volume was not found, or may not be read: both you and the Loamz Agents application need READ VOLUME on it, with USE CATALOG and USE SCHEMA".into(),
        )
    }

    fn tool_list(&self) -> &'static [(&'static str, &'static str)] {
        &TOOLS
    }

    fn tools(&self, scope: &Scope<'_>, names: &[String]) -> Vec<Arc<dyn Tool>> {
        tools::build(&self.data, scope, names)
    }

    fn has_catalogs(&self) -> bool {
        true
    }

    async fn catalogs(&self, who: &Caller, workspace: &str) -> Result<Vec<Catalog>> {
        let token = self.data.token_for(&who.token).await?;
        let found = self
            .data
            .unnarrowed(
                &token,
                &format!("/api/v1/workspaces/{workspace}/securables"),
            )
            .await
            .map_err(Error::Unavailable)?;
        Ok(found["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["kind"] == "catalog")
            .filter_map(|c| {
                Some(Catalog {
                    id: c["id"].as_str()?.to_owned(),
                    name: c["name"].as_str()?.to_owned(),
                })
            })
            .collect())
    }

    fn events(&self) -> Option<&dyn EventSource> {
        Some(self)
    }
}

#[derive(Deserialize)]
struct Page {
    items: Vec<Value>,
    next: String,
}

#[async_trait]
impl EventSource for LoamzData {
    async fn events(
        &self,
        credential: &Credential,
        workspace: &str,
        after: Option<&str>,
    ) -> Result<Events> {
        let feed = format!("/api/v1/workspaces/{workspace}/events");
        let path = match after {
            None => format!("{feed}?latest=true"),
            // Data's cursor is a time and an id; anything else is not put into an address.
            Some(from)
                if from
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-')) =>
            {
                format!("{feed}?limit=100&after={from}")
            }
            Some(_) => return Err(Error::Unavailable("Data's cursor was not readable".into())),
        };
        let value = self
            .data
            .unnarrowed(credential.token(), &path)
            .await
            .map_err(Error::Unavailable)?;
        let page: Page = serde_json::from_value(value)
            .map_err(|e| Error::Unavailable(format!("Data's events were not readable: {e}")))?;
        Ok(Events {
            items: page.items,
            next: page.next,
        })
    }
}
