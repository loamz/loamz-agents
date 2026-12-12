//! One task from the moment it is taken until it is closed or let go.

use std::panic::AssertUnwindSafe;

use futures_util::FutureExt as _;
use tokio::time::{sleep, sleep_until};

use crate::{Ended, Executor, Halt, TaskError, Work, supervisor::Inner};

/// Servers lost in a row while they held the same task: after this many it is the task that is at fault.
const MAX_LOST: i64 = 3;

/// Why a task did not come to its own end.
enum Cut {
    /// It has to be closed, and this is what people are told.
    Short(&'static str),
    Error(TaskError),
}

impl Inner {
    pub(crate) async fn carry_out(&self, work: &Work) {
        let Some(executor) = self.executors.get(&work.task.kind) else {
            tracing::error!(
                kind = work.task.kind.as_str(),
                "nothing here runs this kind of task"
            );
            return;
        };
        let ended = if work.task.lost >= MAX_LOST {
            Err(Cut::Short("the server was lost several times while it ran"))
        } else {
            self.attempt(executor.as_ref(), work).await
        };
        let ended = match ended {
            Ok(ended) => Ok(ended),
            Err(Cut::Short(why)) => executor.give_up(work, why).await,
            Err(Cut::Error(error)) => Err(error),
        };
        self.settle(work, ended).await;
    }

    /// Runs the task until it ends or has to.
    async fn attempt(&self, executor: &dyn Executor, work: &Work) -> Result<Ended, Cut> {
        let running = AssertUnwindSafe(executor.run(work)).catch_unwind();
        let must_end = async {
            let why = work.halted().await;
            if why != Halt::Lost {
                sleep(self.timing.grace).await;
            }
            why
        };
        tokio::select! {
            ended = running => match ended {
                Ok(Ok(ended)) => Ok(ended),
                Ok(Err(error)) => Err(Cut::Error(error)),
                Err(_) => Err(Cut::Short("something went wrong on our side")),
            },
            why = must_end => match why {
                Halt::Lost => Err(Cut::Error(TaskError::Lost)),
                Halt::Closing => Ok(Ended::Left),
                Halt::Stopped => Err(Cut::Short("it was stopped")),
            },
            () = sleep_until(work.deadline() + self.timing.grace) => {
                Err(Cut::Short("it took longer than its time limit"))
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
                self.broken().push(owned.clone());
            }
        }
    }
}
