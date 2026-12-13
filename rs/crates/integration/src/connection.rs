//! A workspace's connections to outside systems: what a kind of connection offers, and how the core hands one over.

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolSpec};

use crate::{EventSource, Files, Result, ResultFiles};

/// How a kind of connection is shown, and what the core asks for when one is added.
#[derive(Clone, Copy, Debug)]
pub struct About {
    pub kind: &'static str, // Never changes: it is saved with every connection
    pub title: &'static str,
    pub address_label: &'static str, // What a person types to say which system it is
    pub address_hint: &'static str,
    pub secret_label: &'static str,
    pub secret_hint: &'static str,
    pub one_per_workspace: bool, // Its tools are then named after the kind
    pub only_admins_add: bool,
    pub has_parts: bool, // An agent is given parts of it, such as catalogs, and none by default
}

/// Identity used to open a connection for one operation.
#[derive(Clone)]
pub enum ActingAs {
    Person {
        sign_in: String,
    }, // The sign-in token stays in memory
    Service, // Use the connection's configured secret
    /// A deployment's customer: the connection's own secret is used, as for `Service`. A system that can tell its own customers apart is
    /// told which one this is, by the server and never by the model, and checks what that customer may see itself.
    Customer {
        user: String,
    },
}

impl ActingAs {
    /// The customer a deployment answers, when there is one.
    #[must_use]
    pub fn customer(&self) -> Option<&str> {
        match self {
            Self::Customer { user } => Some(user),
            Self::Person { .. } | Self::Service => None,
        }
    }
}

/// What a person typed for a connection that is being added or given a new secret.
pub struct NewAddress<'a> {
    pub address: &'a str,
    pub secret: Option<&'a str>,
    pub person: &'a ActingAs,
}

/// Current connection settings. Reopen the link on each use to pick up secret rotation.
pub struct OpenLink {
    pub address: String,
    pub secret: Option<String>,
}

/// One connection of a workspace. It is opened at every use, so a connection that was removed or given another secret changes at once,
/// also for a turn that is under way.
#[async_trait]
pub trait Link: Send + Sync {
    /// What stands in front of the names of its tools, such as `loamz-data` or `mcp.github`.
    fn prefix(&self) -> &str;

    async fn open(&self) -> Result<OpenLink>;

    fn tool_name(&self, tool: &str) -> String {
        format!("{}.{tool}", self.prefix())
    }
}

/// A connection as one turn of an agent uses it.
#[derive(Clone)]
pub struct TurnConnection {
    pub link: Arc<dyn Link>,
    pub acting: ActingAs,
    pub parts: Vec<String>, // What the agent was given of it, by id
    pub result_files: Option<Arc<dyn ResultFiles>>, // When the agent's Python can open files
}

/// Something in a connection that an agent can be given, such as a catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    pub name: String,
}

/// A kind of outside system that a workspace can be connected to.
#[async_trait]
pub trait ConnectionKind: Send + Sync {
    fn about(&self) -> &'static About;

    /// Whether this address is for this kind only, so that nobody reaches the same system by a second way.
    fn claims(&self, _address: &str) -> bool {
        false
    }

    /// Checks a connection before it is saved. Returns the address to keep.
    async fn check(&self, new: &NewAddress<'_>) -> Result<String>;

    /// What it offers now. The names are the system's own, without the connection's prefix.
    async fn offers(&self, link: &dyn Link) -> Result<Vec<ToolSpec>>;

    /// Those of `names` that it has, ready for one turn. Each tool's spec carries the full name.
    async fn tools(
        &self,
        connection: &TurnConnection,
        names: &[&str],
    ) -> Result<Vec<Arc<dyn Tool>>>;

    /// The parts an agent can be given, as far as the one who asks may see them.
    async fn parts(&self, _link: &dyn Link, _acting: &ActingAs) -> Result<Vec<Part>> {
        Ok(Vec::new())
    }

    /// Its files, when knowledge can be imported from it.
    fn files(&self) -> Option<&dyn Files> {
        None
    }

    /// What happens there, when that can wake an agent or start a workflow.
    fn events(&self) -> Option<&dyn EventSource> {
        None
    }
}
