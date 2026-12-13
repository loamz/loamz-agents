//! An agent made ready for a turn, and the executor that runs the turns of every agent.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use loamz_agents_runtime::{Ended, Executor, Lives, Task, TaskError, Work};

use crate::{
    drive::{Cut, Turn, close, ended, taken, tell, within},
    event::Event,
    model::{Model, Usage},
    next::Todo,
    session::{Entry, Session, SessionStore, Step, Then},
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
    /// An error is why it cannot work now, as people are told. When `session.pinned` says a version, that one has calls which are still
    /// open, and has to finish them.
    async fn prepare(&self, task: &Task, session: &Session) -> Result<Agent, String>;

    /// Gives what came with files what is in them.
    async fn attach(&self, _task: &Task, _entries: &mut [Entry]) -> Result<(), String> {
        Ok(())
    }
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
        let (store, prepare) = (self.store.as_ref(), self.prepare.as_ref());
        let live = self.lives.of(&work.task.subject);
        let saved = store.save(owned, &Step::Look, FIRST_RESERVE).await?;
        if owned.generation > 1 {
            live.at(saved.before(), owned.generation);
            tell(&live, &Event::Reset);
        }
        taken(&live, owned, &saved);
        if let Then::Over { state, reason } = &saved.then {
            tell(&live, &ended(*state, reason, "", Usage::default()));
            return Ok(Ended::Closed);
        }
        let mut talk = store.conversation(&work.task.subject).await?;
        if matches!(&saved.then, Then::Go(Todo::Think(open)) if open.is_empty()) {
            talk.session.pinned.clear();
        }
        let prepared = within(work, async {
            prepare.attach(&work.task, &mut talk.entries).await?;
            prepare.prepare(&work.task, &talk.session).await
        });
        let agent = match prepared.await.and_then(|agent| agent.map_err(Cut::Failed)) {
            Ok(agent) => agent,
            Err(cut) => return close(store, work, &live, cut, "").await,
        };
        let mut turn = Turn::new(store, prepare, work, &live, agent, talk, saved.position);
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
