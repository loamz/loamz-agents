use std::sync::Arc;

use loamz_agents_kernel::{Model, TurnLimits, Voice};
use loamz_agents_runtime::{Lives, Runtime};
use loamz_agents_stores::{
    Agents, Approvals, Audit, Budgets, Eraser, Events, Feed, Identities, Installs, Sessions,
    Skills, Tasks, Triggers, Workflows,
};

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
    pub approvals: Approvals,
    pub skills: Skills,
    pub web: crate::web::Web,
    pub knowledge: crate::knowledge::KnowledgeApi,
    pub mcp: Arc<crate::mcp::Mcp>,
    pub audit: Audit,
    pub budgets: Budgets,
    pub eraser: Eraser,
    pub events: Events,
    pub feed: Feed,
    pub identities: Identities,
    pub installs: Installs,
    pub workflows: Workflows,
    pub triggers: Triggers,
    pub model: Arc<dyn Model>,
    /// Speech to text, text to speech and live voice keys.
    pub voice: Arc<dyn Voice>,
    pub verifier: Verifier,
    /// On its own, or with Loamz Data: who is in a workspace, whom tools act as, and where files are.
    pub platform: Arc<dyn Platform>,
    /// The code interpreter, when a sandbox service is configured.
    pub code: Option<Arc<crate::code::Code>>,
}

pub type Shared = Arc<App>;
