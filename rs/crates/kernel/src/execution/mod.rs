//! One turn starts from the store's decision. Every subsequent action comes
//! from saving the previous step, so another worker can resume at that boundary.

mod checkpoint;
mod control;
mod generation;
mod streaming;
mod tools;

use async_trait::async_trait;
use loamz_agents_runtime::{Ended, Executor, Halt, Live, TaskError, Work};

use crate::{
    Agent, AgentLoop, Conversation, Event, Step, Then, Todo, Usage,
    tool::{self, ToolRegistry},
};

use control::{TurnError, close_interrupted_turn, within_deadline};

/// The first save happens before we know how much history the request needs.
const INITIAL_TOKEN_RESERVE: i64 = 12_000;

#[async_trait]
impl Executor for AgentLoop {
    async fn run(&self, work: &Work) -> Result<Ended, TaskError> {
        let owned = &work.task.owned;
        let live = self.lives.of(&work.task.subject);
        let saved = self
            .store
            .save(owned, &Step::Look, INITIAL_TOKEN_RESERVE)
            .await?;

        if owned.generation > 1 {
            // Discard any response streamed by the previous worker after its last save.
            live.at(saved.position_before_incoming(), owned.generation);
            Event::Reset.publish(&live);
        }
        checkpoint::publish_incoming(&live, owned, &saved);
        if let Then::Over { state, reason } = &saved.then {
            Event::terminal(*state, reason, "", Usage::default()).publish(&live);
            return Ok(Ended::Closed);
        }

        let mut conversation = self.store.conversation(&work.task.subject).await?;
        let agent = match self
            .prepare_agent(work, &mut conversation, &saved.then)
            .await
        {
            Ok(agent) => agent,
            Err(error) => return close_interrupted_turn(self, work, &live, error, "").await,
        };
        let mut turn = Turn::new(self, work, &live, agent, conversation, saved.position);
        match turn.execute(saved.then).await {
            Ok(outcome) => Ok(outcome),
            Err(error) => {
                close_interrupted_turn(self, work, &live, error, &turn.pending_response).await
            }
        }
    }

    async fn give_up(&self, work: &Work, reason: &str) -> Result<Ended, TaskError> {
        let live = self.lives.of(&work.task.subject);
        let error = TurnError::Failed(reason.to_owned());
        close_interrupted_turn(self, work, &live, error, "").await
    }
}

impl AgentLoop {
    async fn prepare_agent(
        &self,
        work: &Work,
        conversation: &mut Conversation,
        next: &Then,
    ) -> Result<Agent, TurnError> {
        // Resolve the latest version only when no operation needs the pinned one.
        if matches!(next, Then::Go(Todo::Think(open)) if open.is_empty()) {
            conversation.session.pinned.clear();
        }
        let prepare = async {
            self.prepare
                .attach(&work.task, &mut conversation.entries)
                .await?;
            self.prepare
                .prepare(&work.task, &conversation.session)
                .await
        };
        within_deadline(work, prepare)
            .await?
            .map_err(TurnError::Failed)
    }
}

struct Turn<'a> {
    executor: &'a AgentLoop,
    work: &'a Work,
    live: &'a Live,
    agent: Agent,
    tools: ToolRegistry,
    conversation: Conversation,
    position: i64,
    model_call_count: u32,
    shortening_attempted: bool,
    total_usage: Usage,
    pending_response: String,    // Retain partial output on interruption
    last_saved_response: String, // Text for the completion event
}

impl<'a> Turn<'a> {
    fn new(
        executor: &'a AgentLoop,
        work: &'a Work,
        live: &'a Live,
        agent: Agent,
        conversation: Conversation,
        position: i64,
    ) -> Self {
        let tools = ToolRegistry::new(&agent.tools, &agent.identity);
        Self {
            executor,
            work,
            live,
            agent,
            tools,
            conversation,
            position,
            model_call_count: 0,
            shortening_attempted: false,
            total_usage: Usage::default(),
            pending_response: String::new(),
            last_saved_response: String::new(),
        }
    }

    async fn execute(&mut self, mut next: Then) -> Result<Ended, TurnError> {
        Event::Started {
            run: &self.work.task.owned.id,
            model: self.agent.model.name(),
        }
        .publish(self.live);

        loop {
            let action = match next {
                Then::Go(action) => action,
                Then::Stop => return Err(TurnError::Stopped),
                Then::Over { state, reason } => {
                    Event::terminal(state, &reason, &self.last_saved_response, self.total_usage)
                        .publish(self.live);
                    return Ok(Ended::Closed);
                }
            };

            // Shutdown hands over at a checkpoint. A lost lease forbids any more saves.
            match self.work.halt() {
                Some(Halt::Closing) => return Ok(Ended::Left),
                Some(Halt::Stopped) => return Err(TurnError::Stopped),
                Some(Halt::Lost) => return Err(TaskError::Lost.into()),
                None => {}
            }

            let step = self.execute_action(action).await?;
            next = self.save_checkpoint(step).await?;
        }
    }

    async fn execute_action(&mut self, action: Todo) -> Result<Step, TurnError> {
        match action {
            Todo::Think(open) => self.generate_response(&open).await,
            Todo::Call(operations) => self.execute_tools(&operations).await,
            Todo::Check(operation) => self.recover_operation(operation).await,
            Todo::Doubt(operation) => Ok(tool::request_retry_approval(operation)),
            Todo::Tell(operation, reason) => Ok(tool::skipped_call(&operation, reason)),
        }
    }
}
