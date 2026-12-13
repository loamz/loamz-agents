//! Stop and timeout handling shared by preparation, model calls and tool calls.

use std::future::Future;

use loamz_agents_runtime::{End, Ended, Halt, Live, TaskError, Work};
use tokio::time::sleep_until;

use crate::{AgentLoop, Event};

#[derive(Debug)]
pub(super) enum TurnError {
    Stopped,
    Failed(String),
    Task(TaskError),
}

impl From<TaskError> for TurnError {
    fn from(error: TaskError) -> Self {
        Self::Task(error)
    }
}

/// If cancellation and completion race, cancellation takes priority.
/// Graceful shutdown waits for the current step to finish.
pub(super) async fn within_deadline<T>(
    work: &Work,
    operation: impl Future<Output = T> + Send,
) -> Result<T, TurnError> {
    tokio::select! {
        biased;
        halt = work.cut() => match halt {
            Halt::Lost => Err(TaskError::Lost.into()),
            Halt::Stopped | Halt::Closing => Err(TurnError::Stopped),
        },
        () = sleep_until(work.deadline()) => Err(TurnError::Failed("it took longer than its time limit".into())),
        result = operation => Ok(result),
    }
}

pub(super) async fn close_interrupted_turn(
    executor: &AgentLoop,
    work: &Work,
    live: &Live,
    error: TurnError,
    partial_response: &str,
) -> Result<Ended, TaskError> {
    let reason = match error {
        TurnError::Stopped => "stopped".to_owned(),
        TurnError::Failed(reason) => reason,
        // A storage failure or lost lease belongs to the runtime. Do not attempt another write.
        TurnError::Task(error) => return Err(error),
    };
    let owned = &work.task.owned;
    let end = End::Failed(reason.clone());
    let closed = executor.store.close(owned, &end, partial_response).await?;
    live.at(closed.position, owned.generation);
    Event::Failed { reason: &reason }.publish(live);
    Ok(Ended::Closed)
}
