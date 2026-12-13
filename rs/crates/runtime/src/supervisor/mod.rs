//! One supervisor per server process. Shutdown stops claims first, keeps leases
//! alive while tasks save their progress, then hands remaining work back.

mod claiming;
mod heartbeat;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};

use tokio::{
    sync::watch,
    time::{sleep, timeout},
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{Executor, Halt, Kind, Owned, Places, Stopping, Task, TaskError, TaskStore, Work};

/// How often the runtime looks and how long it waits.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Interval between lease renewals.
    pub beat: Duration,
    /// Maximum time to wait for a lane notification before polling.
    pub look: Duration,
    /// Time allowed for a final checkpoint after a stop request.
    pub grace: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            beat: Duration::from_secs(5),
            look: Duration::from_secs(5),
            grace: Duration::from_secs(20),
        }
    }
}

struct Running {
    generation: i64,
    halt: watch::Sender<Option<Halt>>,
    /// Consecutive heartbeats missing this task generation.
    missed: u8,
}

pub(crate) struct Supervisor {
    pub(crate) store: Arc<dyn TaskStore>,
    executors: OnceLock<HashMap<Kind, Arc<dyn Executor>>>,
    places: Places,
    pub(crate) timing: Timing,
    /// A restart must never inherit leases from the previous process.
    server: String,
    running: Mutex<HashMap<String, Running>>,
    /// Failed tasks whose leases still need to be released.
    pending_release: Mutex<Vec<Owned>>,
    tasks: TaskTracker,
    claiming: TaskTracker,
    closing: CancellationToken,
    closed: CancellationToken,
    left: CancellationToken,
}

/// The runtime of one server.
#[derive(Clone)]
pub struct Runtime(Arc<Supervisor>);

impl Runtime {
    #[must_use]
    pub fn new(store: Arc<dyn TaskStore>, places: Places, timing: Timing) -> Self {
        Self(Arc::new(Supervisor {
            store,
            executors: OnceLock::new(),
            places,
            timing,
            server: uuid::Uuid::new_v4().to_string(),
            running: Mutex::default(),
            pending_release: Mutex::default(),
            tasks: TaskTracker::new(),
            claiming: TaskTracker::new(),
            closing: CancellationToken::new(),
            closed: CancellationToken::new(),
            left: CancellationToken::new(),
        }))
    }

    /// The name tasks are bound to when only this server can run them.
    #[must_use]
    pub fn server(&self) -> &str {
        &self.0.server
    }

    /// Tells the other servers that this one is here, and starts taking tasks. Once: what runs them does not change while the server is
    /// up.
    pub async fn start(&self, executors: HashMap<Kind, Arc<dyn Executor>>) {
        if self.0.executors.set(executors).is_err() {
            return;
        }
        if let Err(error) = self.0.renew_leases().await {
            tracing::warn!(%error, "could not say hello to the other servers");
        }
        let scheduler = self.0.clone();
        let heartbeat = self.0.clone();
        let listener = self.0.clone();
        self.0
            .claiming
            .spawn(async move { scheduler.keep_claiming().await });
        self.0.claiming.close();
        tokio::spawn(async move { heartbeat.maintain_leases().await });
        tokio::spawn(async move { listener.keep_listening().await });
    }

    /// Asks for a task to stop, wherever it runs.
    pub async fn stop(&self, workspace: &str, id: &str) -> Result<Stopping, TaskError> {
        self.0.store.stop(workspace, id).await
    }

    /// Waits until everything here has ended or was handed over. Until then people can still watch, and ask.
    pub async fn closed(&self) {
        self.0.left.cancelled().await;
    }

    /// Takes nothing more, lets every task reach a saved step, and hands the rest to the other servers.
    pub async fn close(&self) {
        let inner = &self.0;
        inner.closing.cancel();
        inner.claiming.wait().await;
        inner.halt_all(Halt::Closing);
        inner.tasks.close();
        // Every task ends within its grace; the rest is for the last save of each.
        let _ = timeout(
            inner.timing.grace + Duration::from_secs(5),
            inner.tasks.wait(),
        )
        .await;
        inner.closed.cancel();
        if let Err(error) = inner.store.leave(&inner.server).await {
            tracing::warn!(%error, "could not say goodbye to the other servers");
        }
        inner.left.cancel();
    }
}

impl Supervisor {
    pub(crate) fn executor(&self, kind: Kind) -> Option<&Arc<dyn Executor>> {
        self.executors.get()?.get(&kind)
    }

    fn running(&self) -> MutexGuard<'_, HashMap<String, Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn pending_release(&self) -> MutexGuard<'_, Vec<Owned>> {
        self.pending_release
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn halt_all(&self, why: Halt) {
        for running in self.running().values() {
            halt(running, why);
        }
    }

    fn hold(&self, task: Task, time: Duration) -> Work {
        let (halt, halted) = watch::channel(None);
        self.running().insert(
            task.owned.id.clone(),
            Running {
                generation: task.owned.generation,
                halt,
                missed: 0,
            },
        );
        Work::new(task, time, halted)
    }

    async fn keep_listening(self: Arc<Self>) {
        loop {
            tokio::select! {
                () = self.closed.cancelled() => return,
                heard = self.store.listen() => if let Err(error) = heard {
                    tracing::warn!(%error, "cannot hear the other servers; looking on a timer meanwhile");
                }
            }
            sleep(Duration::from_secs(1)).await;
        }
    }
}

/// Once lost, a task stays lost.
fn halt(running: &Running, why: Halt) {
    running.halt.send_if_modified(|now| {
        let changes = *now != Some(why) && *now != Some(Halt::Lost);
        if changes {
            *now = Some(why);
        }
        changes
    });
}
