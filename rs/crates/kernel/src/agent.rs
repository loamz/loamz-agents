//! Configuration and host services needed to run an agent.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use loamz_agents_runtime::{Lives, Task};

use crate::{Entry, Model, Session, SessionStore, Tool};

/// Per-turn limits. The runtime sets the overall deadline.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_output_tokens: u32, // Per response
    pub context_tokens: usize,  // Model context window
    pub max_calls: u32,         // Includes memory requests
    pub tool_timeout: Duration, // Per tool invocation
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_output_tokens: 4096,
            context_tokens: 128_000,
            max_calls: 20,
            tool_timeout: Duration::from_mins(1),
        }
    }
}

/// An agent, ready to work for one turn.
pub struct Agent {
    pub version: String, // Pinned while operations are open
    pub instructions: String,
    pub model: Arc<dyn Model>,
    pub tools: Vec<Arc<dyn Tool>>,
    pub identity: String, // Identity used to run tools
    pub ask_first: bool,  // Approval required for ByPolicy tools
    pub limits: Limits,
}

/// Resolve instructions, model and tools using current permissions.
#[async_trait]
pub trait Prepare: Send + Sync + 'static {
    /// Honor `session.pinned` for outstanding operations. Errors are shown to the user.
    async fn prepare(&self, task: &Task, session: &Session) -> Result<Agent, String>;

    /// Load file contents into the messages that reference them.
    async fn attach(&self, _task: &Task, _entries: &mut [Entry]) -> Result<(), String> {
        Ok(())
    }
}

/// Shared dependencies for the executor in `execution/mod.rs`.
pub struct AgentLoop {
    pub store: Arc<dyn SessionStore>,
    pub prepare: Arc<dyn Prepare>,
    pub lives: Lives,
}
