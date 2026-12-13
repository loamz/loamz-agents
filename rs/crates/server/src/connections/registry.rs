//! Finds the connections of a workspace, each together with the add-on that knows its kind.

use std::sync::Arc;

use loamz_agents_integration::{ConnectionKind, Link};
use loamz_agents_stores::{Connection, Connections};

use super::{
    link::{WorkspaceLink, tool_prefix},
    vault::{self, SecretStore},
};
use crate::error::Result;

pub struct WorkspaceConnections {
    pub(crate) store: Connections,
    kinds: Vec<Arc<dyn ConnectionKind>>,
    vault: Option<Arc<dyn SecretStore>>,
}

/// A connection that can be used.
pub(crate) struct LinkedConnection {
    pub kind: Arc<dyn ConnectionKind>,
    pub link: Arc<dyn Link>,
}

impl WorkspaceConnections {
    #[must_use]
    pub fn new(
        store: Connections,
        kinds: &[Arc<dyn ConnectionKind>],
        vault: Option<Arc<dyn SecretStore>>,
    ) -> Self {
        Self {
            store,
            kinds: kinds.to_vec(),
            vault,
        }
    }

    pub(crate) fn kinds(&self) -> &[Arc<dyn ConnectionKind>] {
        &self.kinds
    }

    pub(super) fn kind(&self, id: &str) -> Option<&Arc<dyn ConnectionKind>> {
        self.kinds.iter().find(|kind| kind.about().kind == id)
    }

    /// `None` for a kind that this server does not have any more: its add-on was taken out.
    pub(super) fn linked(&self, connection: &Connection) -> Option<LinkedConnection> {
        let kind = self.kind(&connection.kind)?.clone();
        let link = WorkspaceLink {
            prefix: tool_prefix(kind.about(), &connection.name),
            connections: self.store.clone(),
            vault: self.vault.clone(),
            workspace: connection.workspace.clone(),
            id: connection.id.clone(),
        };
        Some(LinkedConnection {
            kind,
            link: Arc::new(link),
        })
    }

    /// Every connection of the workspace that can be used.
    pub(super) async fn all(&self, workspace: &str) -> Result<Vec<LinkedConnection>> {
        let connections = self.store.list(workspace).await?;
        Ok(connections.iter().filter_map(|c| self.linked(c)).collect())
    }

    pub(crate) async fn find(&self, workspace: &str, id: &str) -> Result<Option<LinkedConnection>> {
        let connection = self.store.get(workspace, id).await?;
        Ok(connection.and_then(|connection| self.linked(&connection)))
    }

    /// Whether the workspace has a connection whose tools are named after `prefix` and that agents are given parts of.
    pub(crate) async fn has_parts(&self, workspace: &str, prefix: &str) -> Result<bool> {
        let mut connections = self.all(workspace).await?.into_iter();
        Ok(connections.any(|c| c.link.prefix() == prefix && c.kind.about().has_parts))
    }

    /// Whether only an outside system may publish on this topic.
    pub(crate) fn reserves_topic(&self, topic: &str) -> bool {
        let mut sources = self.kinds.iter().filter_map(|kind| kind.events());
        sources.any(|source| source.topics().contains(&topic))
    }

    /// Keeps a secret and returns its reference: empty when there is none to keep.
    pub(super) async fn keep_secret(&self, secret: Option<&str>) -> Result<String> {
        let Some(secret) = secret else {
            return Ok(String::new());
        };
        let reference = vault::new_reference();
        self.vault()?.write(&reference, secret).await?;
        Ok(reference)
    }

    pub(super) async fn destroy_secret(&self, reference: &str) -> Result<()> {
        if reference.is_empty() {
            return Ok(());
        }
        self.vault()?.destroy(reference).await
    }

    fn vault(&self) -> Result<&dyn SecretStore> {
        self.vault.as_deref().ok_or_else(vault::unavailable)
    }
}
