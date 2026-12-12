//! Where the server runs: on its own ([`Standalone`]) or with Loamz Data ([`LoamzData`]). The choice is made once, at start;
//! the rest of the server asks the [`Platform`] it was given and never which one it is.

pub mod data;
pub mod standalone;

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_kernel::Tool;
use serde_json::Value;

use crate::{
    auth::Caller,
    error::{Error, Result},
    files::Files,
    member::Standing,
};
pub use data::LoamzData;
pub use standalone::{LocalFiles, Standalone, Workspaces};

/// What tools act with: a token for Loamz Data that stands for a person or a workflow. Empty where nobody else is asked.
#[derive(Clone, Default)]
pub struct Credential(String);

impl Credential {
    #[must_use]
    pub fn new(token: String) -> Self {
        Self(token)
    }

    #[must_use]
    pub fn token(&self) -> &str {
        &self.0
    }
}

/// Where a run's tools work, as whom, and in which catalogs.
pub struct Scope<'a> {
    pub workspace: &'a str,
    pub credential: &'a Credential,
    pub catalogs: &'a [String],
    pub(crate) file_run: Option<Arc<crate::code::FileRun>>,
}

/// A catalog an agent may be given.
pub struct Catalog {
    pub id: String,
    pub name: String,
}

/// One page of events from outside.
pub struct Events {
    pub items: Vec<Value>,
    /// Where the next page starts.
    pub next: String,
}

/// Events from outside that can start workflows.
#[async_trait]
pub trait EventSource: Send + Sync {
    /// The workspace's events after `after`; with `None`, only where the feed stands now.
    async fn events(
        &self,
        credential: &Credential,
        workspace: &str,
        after: Option<&str>,
    ) -> Result<Events>;
}

#[async_trait]
pub trait Platform: Send + Sync {
    /// The person's standing in a workspace; `None` if they do not belong to it.
    async fn standing(&self, who: &Caller, workspace: &str) -> Result<Option<Standing>>;

    /// What tools act with when a person asks.
    async fn act_for(&self, who: &Caller) -> Result<Credential>;

    /// What tools act with in a workflow; `None` if the workspace has given its workflows no identity.
    async fn act_for_workflow(&self, workspace: &str) -> Result<Option<Credential>>;

    /// Refuses a token that cannot be the identity of the workspace's workflows.
    async fn check_workflow_identity(&self, workspace: &str, token: &str) -> Result<()>;

    /// The files knowledge can import, if there are any.
    fn files(&self) -> Option<Arc<dyn Files>>;

    /// What to say when a volume to import from is not found.
    fn volume_missing(&self) -> Error {
        Error::NotFound
    }

    /// The tools this platform adds: each name and what it does.
    fn tool_list(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    /// Those of `names` that are this platform's tools, ready for one run.
    fn tools(&self, _scope: &Scope<'_>, _names: &[String]) -> Vec<Arc<dyn Tool>> {
        Vec::new()
    }

    /// Whether agents can be limited to catalogs.
    fn has_catalogs(&self) -> bool {
        false
    }

    /// The catalogs the person can see.
    async fn catalogs(&self, _who: &Caller, _workspace: &str) -> Result<Vec<Catalog>> {
        Ok(Vec::new())
    }

    /// The workspaces and members this server keeps itself; `None` when someone else keeps them.
    fn own_workspaces(&self) -> Option<&Workspaces> {
        None
    }

    /// The folders members upload to here; `None` when files live elsewhere.
    fn uploads(&self) -> Option<&LocalFiles> {
        None
    }

    fn events(&self) -> Option<&dyn EventSource> {
        None
    }
}
