//! One task while it runs, and what an executor is.

use std::time::Duration;

use async_trait::async_trait;
use tokio::{sync::watch, time::Instant};

use crate::{End, Task, TaskError};

/// Why a running task has to end before it is finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// A person stopped it: save what there is and end.
    Stopped,
    /// The server is shutting down: reach a saved step; another server goes on from there.
    Closing,
    /// It is not this server's any more: nothing can be saved.
    Lost,
}

/// A task that this server runs now.
#[derive(Clone)]
pub struct Work {
    pub task: Task,
    deadline: Instant,
    halt: watch::Receiver<Option<Halt>>,
}

impl Work {
    pub(crate) fn new(task: Task, limit: Duration, halt: watch::Receiver<Option<Halt>>) -> Self {
        Self {
            task,
            deadline: Instant::now() + limit,
            halt,
        }
    }

    /// When its time is over. One moment for everything it does: getting ready, models and tools.
    #[must_use]
    pub const fn deadline(&self) -> Instant {
        self.deadline
    }

    /// Whether it has to end, and why. Asked before anything is started.
    #[must_use]
    pub fn halt(&self) -> Option<Halt> {
        *self.halt.borrow()
    }

    /// Waits until it has to end.
    pub async fn halted(&self) -> Halt {
        self.until(|_| true).await
    }

    /// Waits until what is under way has to be dropped. A server that closes is no reason: there is time to finish the step.
    pub async fn cut(&self) -> Halt {
        self.until(|why| why != Halt::Closing).await
    }

    async fn until(&self, wanted: impl Fn(Halt) -> bool + Send) -> Halt {
        let mut halt = self.halt.clone();
        loop {
            if let Some(why) = *halt.borrow_and_update()
                && wanted(why)
            {
                return why;
            }
            if halt.changed().await.is_err() {
                return Halt::Lost;
            }
        }
    }
}

/// What an executor says when it is through.
#[derive(Debug)]
pub enum Ended {
    /// Close the task like this.
    With(End),
    /// It is closed already: the executor saved its result and the end in one transaction.
    Closed,
    /// It got to a saved step and left the task open for another server, as it was asked to.
    Left,
}

/// Does one kind of work. It saves as it goes; what it has not saved when it ends is gone.
#[async_trait]
pub trait Executor: Send + Sync + 'static {
    async fn run(&self, work: &Work) -> Result<Ended, TaskError>;

    /// Closes a task that will not be run to its end, and whatever of its own depends on it.
    async fn give_up(&self, _work: &Work, why: &str) -> Result<Ended, TaskError> {
        Ok(Ended::With(End::Failed(why.to_owned())))
    }
}
