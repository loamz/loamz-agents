//! The store commits a step, incorporates incoming messages and chooses the next action
//! in one transaction. The transcript and the list of open operations have separate lifetimes.

mod conversation;
mod operations;

use async_trait::async_trait;
use loamz_agents_runtime::{End, Owned, State, TaskError};

use crate::{
    decision::Todo,
    model::{Original, Usage},
};

pub use conversation::{Cause, Conversation, Entry, Measured, SentFile, Session};
pub use operations::{Answered, ExecState, Operation, Standing, Unread};

/// A single atomic change to a session.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Look, // Recheck the saved state
    Said {
        text: String, // Model response
        operations: Vec<Operation>,
        original: Option<Original>,
        usage: Usage,
        pinned: String,
    },
    Answered(Vec<Answered>),
    Ask(Operation), // Ask for approval or permission to retry
    Summary {
        text: String,
        upto: i64, // Last sequence covered by the summary
        usage: Usage,
    },
}

/// Committed position, incoming messages and the next action from the store.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub taken: Vec<Entry>, // Incoming messages added during the save
    pub position: i64,     // Latest committed sequence
    pub then: Then,
}

impl Saved {
    /// Position just before the incoming messages were appended.
    pub(crate) fn position_before_incoming(&self) -> i64 {
        let incoming_count = i64::try_from(self.taken.len()).unwrap_or(i64::MAX);
        self.position.saturating_sub(incoming_count)
    }
}

/// Instruction returned by the store after committing a step.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Go(Todo), // Run the selected action
    Stop,     // Stop requested, executor must close the turn
    Over {
        state: State, // Final state committed by the store
        reason: String,
    },
}

/// Final position and status of an interrupted turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed {
    pub state: State,
    pub position: i64, // Latest committed sequence
}

/// All changes require a valid task lease. A worker that loses ownership
/// receives [`TaskError::Lost`] and must stop writing.
#[async_trait]
pub trait SessionStore: Send + Sync + 'static {
    async fn conversation(&self, session: &str) -> Result<Conversation, TaskError>;

    /// Commit a step, accept incoming messages and decide what to do next in
    /// one transaction. Reserve tokens against the budget for the next request.
    async fn save(&self, owned: &Owned, step: &Step, reserve: i64) -> Result<Saved, TaskError>;

    /// Record an operation before dispatch. A stop request returns `false`
    /// and the executor must skip the tool call.
    async fn start(&self, owned: &Owned, operation: &str) -> Result<bool, TaskError>;

    /// Save partial output on interruption. Pending approvals stay open.
    async fn close(&self, owned: &Owned, end: &End, said: &str) -> Result<Closed, TaskError>;
}
