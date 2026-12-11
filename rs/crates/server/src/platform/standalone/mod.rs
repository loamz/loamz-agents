//! The server on its own: it keeps its own workspaces and members, and files are folders on its disk.

mod local_files;

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_stores::Directory;

use super::{Credential, Platform};
use crate::{
    auth::Caller,
    error::{Error, Result},
    files::Files,
    member::Standing,
};
pub use local_files::LocalFiles;

/// The workspaces this server keeps.
pub struct Workspaces {
    pub directory: Directory,
    /// The subjects of the installation's admins: who creates workspaces.
    pub admins: Vec<String>,
}

pub struct Standalone {
    workspaces: Workspaces,
    /// None when the operator named no folder to keep files in.
    files: Option<LocalFiles>,
}

impl Standalone {
    #[must_use]
    pub fn new(workspaces: Workspaces, files: Option<LocalFiles>) -> Self {
        Self { workspaces, files }
    }
}

#[async_trait]
impl Platform for Standalone {
    async fn standing(&self, who: &Caller, workspace: &str) -> Result<Option<Standing>> {
        let role = self
            .workspaces
            .directory
            .role(workspace, &who.subject)
            .await?;
        Ok(role.as_deref().and_then(Standing::parse))
    }

    async fn act_for(&self, _: &Caller) -> Result<Credential> {
        Ok(Credential::default())
    }

    /// There is nobody to read as: the approved tools (knowledge, MCP) need no token.
    async fn act_for_workflow(&self, _: &str) -> Result<Option<Credential>> {
        Ok(Some(Credential::default()))
    }

    async fn check_workflow_identity(&self, _: &str, _: &str) -> Result<()> {
        Err(Error::Invalid(
            "a workflow identity is Loamz Data's; this server runs without it".into(),
        ))
    }

    fn files(&self) -> Option<Arc<dyn Files>> {
        let files = self.files.clone()?;
        Some(Arc::new(files))
    }

    fn own_workspaces(&self) -> Option<&Workspaces> {
        Some(&self.workspaces)
    }

    fn uploads(&self) -> Option<&LocalFiles> {
        self.files.as_ref()
    }
}
