use std::sync::Arc;

use loamz_agents_kernel::{Limits, Model, Voice};
use loamz_agents_stores::{
    Agents, Audit, Budgets, Bus, Eraser, Feed, Identities, Installs, Skills, Threads, Workflows,
};
use tokio::sync::{Semaphore, broadcast};

use crate::{auth::Verifier, platform::Platform};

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
    /// On its own, or with Loamz Data: who is in a workspace, whom tools act as, and where files are.
    pub platform: Arc<dyn Platform>,
    /// The code interpreter, when a sandbox service is configured.
    pub code: Option<Arc<crate::code::Code>>,
    pub limits: Limits,
    /// The id of a run that has new events, so a stream that waits wakes at once.
    pub wake: broadcast::Sender<String>,
}

pub type Shared = Arc<App>;
