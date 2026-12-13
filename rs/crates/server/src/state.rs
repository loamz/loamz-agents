use std::sync::Arc;

use loamz_agents_kernel::{Model, TurnLimits, Voice};
use loamz_agents_runtime::{Lives, Runtime};
use loamz_agents_stores::{
    Agents, Approvals, Audit, Budgets, Deployments, Eraser, Events, Feed, Installs, Sessions,
    Skills, Tasks, ToolApprovals, Triggers, Workflows,
};

use crate::{
    auth::Verifier,
    connections::WorkspaceConnections,
    files::LocalFiles,
    sessions::{Peers, SignIns},
    spaces::Workspaces,
};

/// Nothing a person could lose is held here: conversations, what has to happen next and the audit are in the database. What is here is how
/// to reach the database, the model and what workspaces are connected to, the text that is just being written, and the sign-ins of
/// people who are here.
pub struct App {
    pub workspaces: Workspaces,
    /// The files this server keeps itself, when the operator named a folder for them.
    pub files: Option<LocalFiles>,
    /// The only way to any system outside.
    pub connections: Arc<WorkspaceConnections>,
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
    pub deployments: Deployments,
    pub approvals: Approvals,
    pub skills: Skills,
    pub web: crate::web::Web,
    pub knowledge: crate::knowledge::KnowledgeApi,
    pub audit: Audit,
    pub budgets: Budgets,
    pub eraser: Eraser,
    pub events: Events,
    pub feed: Feed,
    pub installs: Installs,
    pub workflows: Workflows,
    pub tool_approvals: ToolApprovals,
    pub triggers: Triggers,
    pub model: Arc<dyn Model>,
    /// Speech to text, text to speech and live voice keys.
    pub voice: Arc<dyn Voice>,
    pub verifier: Verifier,
    /// The code interpreter, when a sandbox service is configured.
    pub code: Option<Arc<crate::code::Code>>,
}

pub type Shared = Arc<App>;
