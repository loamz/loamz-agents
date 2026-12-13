//! One task from the moment it is taken until it is closed or let go.

use std::panic::AssertUnwindSafe;

use futures_util::FutureExt as _;
use tokio::time::{sleep, sleep_until};

use crate::{Ended, Executor, Halt, TaskError, Work, supervisor::Supervisor};

/// Servers lost in a row while they held the same task: after this many it is the task that is at fault.
const MAX_LOST: i64 = 3;

/// Why a task did not come to its own end.
enum Interruption {
    /// It has to be closed, and this is what people are told.
    GiveUp(&'static str),
    Task(TaskError),
}

impl Supervisor {
    pub(crate) async fn carry_out(&self, work: &Work) {
        let Some(executor) = self.executor(work.task.kind) else {
            tracing::error!(
                kind = work.task.kind.as_str(),
                "nothing here runs this kind of task"
            );
            return;
        };
        let ended = if work.task.lost >= MAX_LOST {
            Err(Interruption::GiveUp(
                "the server was lost several times while it ran",
            ))
        } else {
            self.attempt(executor.as_ref(), work).await
        };
        let ended = match ended {
            Ok(ended) => Ok(ended),
            Err(Interruption::GiveUp(why)) => executor.give_up(work, why).await,
            Err(Interruption::Task(error)) => Err(error),
        };
        self.settle(work, ended).await;
    }

    /// A lost lease bypasses the grace period because a new server may already own the task.
    async fn attempt(&self, executor: &dyn Executor, work: &Work) -> Result<Ended, Interruption> {
        let running = AssertUnwindSafe(executor.run(work)).catch_unwind();
        let stop_after_grace = async {
            let why = work.halted().await;
            if why != Halt::Lost {
                sleep(self.timing.grace).await;
            }
            why
        };
        tokio::select! {
            ended = running => match ended {
                Ok(Ok(ended)) => Ok(ended),
                Ok(Err(error)) => Err(Interruption::Task(error)),
                Err(_) => Err(Interruption::GiveUp("something went wrong on our side")),
            },
            why = stop_after_grace => match why {
                Halt::Lost => Err(Interruption::Task(TaskError::Lost)),
                Halt::Closing => Ok(Ended::Left),
                Halt::Stopped => Err(Interruption::GiveUp("it was stopped")),
            },
            () = sleep_until(work.deadline() + self.timing.grace) => {
                Err(Interruption::GiveUp("it took longer than its time limit"))
            }
        }
    }

    /// Closes the task as its executor says, or lets go of it.
    pub(crate) async fn settle(&self, work: &Work, ended: Result<Ended, TaskError>) {
        let owned = &work.task.owned;
        let saved = match ended {
            Ok(Ended::With(end)) => self.store.finish(owned, &end).await.map(drop),
            Ok(Ended::Closed) => Ok(()),
            Ok(Ended::Left) => self.store.let_go(owned, false).await,
            Err(error) => Err(error),
        };
        match saved {
            Ok(()) => {}
            Err(TaskError::Lost) => {
                tracing::info!(task = %owned.id, "the task is another server's now");
            }
            Err(error) => {
                // Taken up again from its last saved step, by whoever gets it first.
                tracing::error!(%error, task = %owned.id, "a task could not go on");
                self.pending_release().push(owned.clone());
            }
        }
    }
}
