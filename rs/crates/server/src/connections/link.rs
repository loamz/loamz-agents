//! A connection of a workspace as an add-on sees it. Nothing of it is kept: every use reads the database and the vault again.

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_integration::{About, Error, Link, OpenLink, Result};
use loamz_agents_stores::{Connection, Connections};

use super::vault::SecretStore;

pub(super) struct WorkspaceLink {
    pub connections: Connections,
    pub vault: Option<Arc<dyn SecretStore>>,
    pub workspace: String,
    pub id: String,
    pub prefix: String,
}

/// What stands in front of the names of a connection's tools. A kind that a workspace has once needs no second name.
pub(super) fn tool_prefix(about: &About, name: &str) -> String {
    if about.one_per_workspace {
        about.kind.to_owned()
    } else {
        format!("{}.{name}", about.kind)
    }
}

fn unreadable() -> Error {
    Error::Unavailable("the connection could not be read".into())
}

impl WorkspaceLink {
    async fn secret_of(&self, connection: &Connection) -> Result<Option<String>> {
        if connection.secret_ref.is_empty() {
            return Ok(None);
        }
        let vault = self.vault.as_ref().ok_or_else(unreadable)?;
        let secret = vault.get(&connection.secret_ref).await;
        Ok(Some(secret.map_err(|_| unreadable())?))
    }
}

#[async_trait]
impl Link for WorkspaceLink {
    fn prefix(&self) -> &str {
        &self.prefix
    }

    async fn open(&self) -> Result<OpenLink> {
        let connection = self.connections.get(&self.workspace, &self.id).await;
        let connection = connection.map_err(|error| {
            tracing::error!(%error, "a connection could not be read");
            unreadable()
        })?;
        let connection = connection.ok_or(Error::NotFound)?;
        Ok(OpenLink {
            secret: self.secret_of(&connection).await?,
            address: connection.address,
        })
    }
}
