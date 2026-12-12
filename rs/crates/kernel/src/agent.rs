//! An agent made ready for a turn, and the executor that runs the turns of every agent.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use loamz_agents_runtime::{Ended, Executor, Lives, Task, TaskError, Work};

use crate::{
    drive::{Cut, Turn, close, tell, within},
    event::Event,
    model::Model,
    session::{Conversation, SessionStore, Step, Then},
    tool::Tool,
};

/// The bounds of a turn. How long it may take is the runtime's business.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// What one answer of the model may be.
    pub max_output_tokens: u32,
    /// What the model can be shown at most.
    pub context_tokens: usize,
    /// How often the model is asked in one turn.
    pub max_calls: u32,
    pub tool_timeout: Duration,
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
    /// Which version of it this is. A session keeps it while a call is open.
    pub version: String,
    pub instructions: String,
    pub model: Arc<dyn Model>,
    pub tools: Vec<Arc<dyn Tool>>,
    /// As whom its tools run.
    pub identity: String,
    /// Whether a person has to agree to calls of tools that leave it to the agent.
    pub ask_first: bool,
    pub limits: Limits,
}

/// Makes an agent ready: its instructions, model and tools, with the rights of whoever it works for as they are today.
#[async_trait]
pub trait Prepare: Send + Sync + 'static {
    /// An error is why it cannot work now, as people are told. Files in the conversation can be attached on the way.
    async fn prepare(&self, task: &Task, talk: &mut Conversation) -> Result<Agent, String>;
}

/// Runs the turns of every agent.
pub struct AgentLoop {
    pub store: Arc<dyn SessionStore>,
    pub prepare: Arc<dyn Prepare>,
    pub lives: Lives,
}

/// Before the conversation is read, its size is not known: what is held back for the first call of the model.
const FIRST_RESERVE: i64 = 12_000;

#[async_trait]
impl Executor for AgentLoop {
    async fn run(&self, work: &Work) -> Result<Ended, TaskError> {
        let owned = &work.task.owned;
        let live = self.lives.of(&work.task.subject);
        let saved = self.store.save(owned, &Step::Look, FIRST_RESERVE).await?;
        if matches!(saved.then, Then::Over { .. }) {
            return Ok(Ended::Closed);
        }
        let mut talk = self.store.conversation(&work.task.subject).await?;
        let prepared = within(work, self.prepare.prepare(&work.task, &mut talk)).await;
        let agent = match prepared.and_then(|agent| agent.map_err(Cut::Failed)) {
            Ok(agent) => agent,
            Err(cut) => return close(self.store.as_ref(), work, &live, cut, "").await,
        };
        live.at(saved.position, owned.generation);
        if owned.generation > 1 {
            tell(&live, &Event::Reset);
        }
        let store = self.store.as_ref();
        let mut turn = Turn::new(store, work, &live, agent, talk, saved.position);
        match turn.go_on(saved.then).await {
            Ok(ended) => Ok(ended),
            Err(cut) => close(store, work, &live, cut, turn.said()).await,
        }
    }

    async fn give_up(&self, work: &Work, why: &str) -> Result<Ended, TaskError> {
        let live = self.lives.of(&work.task.subject);
        let cut = Cut::Failed(why.to_owned());
        close(self.store.as_ref(), work, &live, cut, "").await
    }
}
