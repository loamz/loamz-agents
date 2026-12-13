use std::sync::Arc;

use loamz_agents_kernel::{Limits, Model, TurnLimits, Voice};
use loamz_agents_runtime::{Lives, Runtime};
use loamz_agents_stores::{
    Agents, Audit, Budgets, Bus, Eraser, Feed, Identities, Installs, Sessions, Skills, Tasks,
    Workflows,
};
use tokio::sync::Semaphore;

use crate::{
    auth::Verifier,
    platform::Platform,
    sessions::{Peers, SignIns},
};

/// Nothing a person could lose is held here: conversations, what has to happen next and the audit are in the database. What is here is how
/// to reach the database, Data and the model, the text that is just being written, and the sign-ins of people who are here.
pub struct App {
    pub sessions: Sessions,
    pub tasks: Tasks,
    /// Does the work that is due, on as many places as this server has.
    pub runtime: Runtime,
    pub lives: Lives,
    pub sign_ins: SignIns,
    pub peers: Peers,
    /// The bounds of one turn of an agent.
    pub turns: TurnLimits,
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
    /// The bounds of an agent in a workflow step.
    pub limits: Limits,
}

pub type Shared = Arc<App>;
