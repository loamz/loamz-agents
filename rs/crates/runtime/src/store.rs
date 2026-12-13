//! What the runtime asks of the database. Its clock is the database's, so servers whose clocks differ agree on what is due and
//! whose lease is over.

use std::time::Duration;

use async_trait::async_trait;

use crate::{Beat, Bell, End, Lane, Owned, State, Stopping, Task};

/// How long a task stays a server's without a sign of life from it. Every save and every beat starts it again.
pub const LEASE: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum TaskError {
    /// Another server has the task, or this one was silent for too long. Nothing was saved.
    #[error("this server no longer holds the task")]
    Lost,
    #[error("the store: {0}")]
    Store(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// What waits in a lane.
#[derive(Clone, Debug, Default)]
pub struct Due {
    pub now_ms: i64,
    /// Every workspace with something queued, and when the first of it is due.
    pub workspaces: Vec<(String, i64)>,
}

/// Why nobody will run a task any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abandoned {
    /// No place became free in the time a person waits for an answer.
    NoPlace,
    /// It needs the sign-in of a person whose server is gone, and they did not come back.
    NobodyBack,
}

impl Abandoned {
    /// As people are told.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NoPlace => "the server is busy; try again in a moment",
            Self::NobodyBack => "it was interrupted, and nobody came back to continue it",
        }
    }
}

#[async_trait]
pub trait TaskStore: Send + Sync + 'static {
    fn bell(&self) -> &Bell;

    /// Passes on the rings of other servers for as long as it runs. Where there are none (`SQLite`), it just waits.
    async fn listen(&self) -> Result<(), TaskError>;

    async fn due(&self, lane: Lane) -> Result<Due, TaskError>;

    /// Takes up to `limit` due tasks of one workspace for `server`, the oldest first: never two of a line, and none that is bound to
    /// another server.
    async fn take(
        &self,
        server: &str,
        lane: Lane,
        workspace: &str,
        limit: usize,
    ) -> Result<Vec<Task>, TaskError>;

    /// Takes over up to `limit` tasks of a lane whose server was lost.
    async fn take_over(
        &self,
        server: &str,
        lane: Lane,
        limit: usize,
    ) -> Result<Vec<Task>, TaskError>;

    /// Takes the tasks that nobody will run any more, only to close them.
    async fn take_abandoned(&self, server: &str) -> Result<Vec<(Task, Abandoned)>, TaskError>;

    /// Says that `server` is alive, renews its leases and tells what it still holds.
    async fn beat(&self, server: &str) -> Result<Vec<Beat>, TaskError>;

    /// Says that `server` shuts down: others need not wait to see that it is gone.
    async fn leave(&self, server: &str) -> Result<(), TaskError>;

    /// Ends a task. A stop that was asked before this wins: the answer is the state the task has now.
    async fn finish(&self, owned: &Owned, end: &End) -> Result<State, TaskError>;

    /// Asks for a task to stop.
    async fn stop(&self, workspace: &str, id: &str) -> Result<Stopping, TaskError>;

    /// Gives up a task that is not finished, for any server to go on with. `broke` counts it as a lost server, so a task that breaks
    /// every time comes to an end.
    async fn let_go(&self, owned: &Owned, broke: bool) -> Result<(), TaskError>;
}
