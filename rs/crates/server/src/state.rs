use std::sync::Arc;

use loamz_agents_kernel::{Limits, Model, Voice};
use loamz_agents_stores::{
    Agents, Audit, Budgets, Bus, Directory, Eraser, Feed, Identities, Installs, Skills, Threads,
    Workflows,
};
use tokio::sync::{Semaphore, broadcast};

use crate::{
    auth::Verifier,
    data::Data,
    files::{Files, LocalFiles},
    member::Membership,
};

/// Nothing a person could lose is held here: runs, their events, stops and the audit are in the database. What is here is how to reach
/// the database, Data and the model, and a nudge for streams that are waiting (the database is read again on a timer either way).
pub struct App {
    pub threads: Threads,
    pub agents: Agents,
    pub skills: Skills,
    pub web: crate::web::Web,
    pub knowledge: crate::knowledge::KnowledgeApi,
    pub mcp: Arc<crate::mcp::Mcp>,
    pub audit: Audit,
    pub budgets: Budgets,
    pub bus: Bus,
    pub eraser: Eraser,
    pub feed: Feed,
    pub identities: Identities,
    pub installs: Installs,
    pub workflows: Workflows,
    /// How many workflow steps run at once on this server.
    pub slots: Arc<Semaphore>,
    pub model: Arc<dyn Model>,
    /// Speech to text, text to speech and live voice keys.
    pub voice: Arc<dyn Voice>,
    pub verifier: Verifier,
    /// Loamz Data, when the server runs with it: the tables agents read, volume files, workflow identities and events.
    pub data: Option<Arc<Data>>,
    /// The files a knowledge import reads: Data's volumes, or this server's folders.
    pub files: Option<Arc<dyn Files>>,
    /// The folders of a server without Data, which members upload to.
    pub local_files: Option<LocalFiles>,
    /// The code interpreter, when a sandbox service is configured.
    pub code: Option<Arc<crate::code::Code>>,
    /// Who is in a workspace.
    pub membership: Arc<dyn Membership>,
    /// The server's own workspaces, when it runs without Data.
    pub local: Option<Local>,
    pub limits: Limits,
    /// The id of a run that has new events, so a stream that waits wakes at once.
    pub wake: broadcast::Sender<String>,
}

pub type Shared = Arc<App>;

/// What a server without Loamz Data keeps of workspaces.
pub struct Local {
    pub directory: Directory,
    /// The subjects of the installation's admins: who creates workspaces.
    pub admins: Vec<String>,
}
