//! Runs the tasks of this server: takes what is due when there is a place for it, keeps hold of it, and lets go of it when it ends,
//! when a person stops it, when its time is over or when the server shuts down.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};

use tokio::{
    sync::watch,
    time::{Instant, sleep, sleep_until, timeout},
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    Executor, Halt, Kind, LEASE, Lane, Owned, Places, Stopping, Task, TaskError, TaskStore, Work,
};

/// How often the runtime looks and how long it waits.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Between two signs of life.
    pub beat: Duration,
    /// Between two looks at a lane that nothing rang for.
    pub look: Duration,
    /// What a task has to reach a saved step once it must end.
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
    /// Beats in a row that did not name it.
    missed: u8,
}

pub(crate) struct Inner {
    pub(crate) store: Arc<dyn TaskStore>,
    executors: OnceLock<HashMap<Kind, Arc<dyn Executor>>>,
    places: Places,
    pub(crate) timing: Timing,
    /// This start of the server: a restarted server is another one.
    server: String,
    running: Mutex<HashMap<String, Running>>,
    /// Tasks that ended here with an error and still count as ours in the database.
    broken: Mutex<Vec<Owned>>,
    tasks: TaskTracker,
    claiming: TaskTracker,
    closing: CancellationToken,
    closed: CancellationToken,
    left: CancellationToken,
}

/// The runtime of one server.
#[derive(Clone)]
pub struct Runtime(Arc<Inner>);

impl Runtime {
    #[must_use]
    pub fn new(store: Arc<dyn TaskStore>, places: Places, timing: Timing) -> Self {
        Self(Arc::new(Inner {
            store,
            executors: OnceLock::new(),
            places,
            timing,
            server: uuid::Uuid::new_v4().to_string(),
            running: Mutex::default(),
            broken: Mutex::default(),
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
        if let Err(error) = self.0.beat().await {
            tracing::warn!(%error, "could not say hello to the other servers");
        }
        let (claims, beats, listens) = (self.0.clone(), self.0.clone(), self.0.clone());
        self.0
            .claiming
            .spawn(async move { claims.keep_claiming().await });
        self.0.claiming.close();
        tokio::spawn(async move { beats.keep_beating().await });
        tokio::spawn(async move { listens.keep_listening().await });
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

impl Inner {
    pub(crate) fn executor(&self, kind: Kind) -> Option<&Arc<dyn Executor>> {
        self.executors.get()?.get(&kind)
    }

    fn running(&self) -> MutexGuard<'_, HashMap<String, Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn broken(&self) -> MutexGuard<'_, Vec<Owned>> {
        self.broken.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn halt_all(&self, why: Halt) {
        for running in self.running().values() {
            halt(running, why);
        }
    }

    async fn keep_claiming(self: Arc<Self>) {
        let now = Instant::now();
        let mut next: HashMap<Lane, Instant> = Lane::ALL.map(|lane| (lane, now)).into();
        let mut recover = now;
        loop {
            let soonest = next.values().copied().fold(recover, Instant::min);
            let lanes = tokio::select! {
                () = self.closing.cancelled() => return,
                lanes = self.store.bell().rung() => lanes,
                () = sleep_until(soonest) => {
                    let now = Instant::now();
                    next.iter().filter(|(_, at)| **at <= now).map(|(lane, _)| *lane).collect()
                }
            };
            if recover <= Instant::now() {
                if let Err(error) = self.recover().await {
                    tracing::warn!(%error, "could not look for lost tasks");
                }
                recover = Instant::now() + self.timing.look;
            }
            for lane in lanes {
                let wait = self.claim(lane).await.unwrap_or_else(|error| {
                    tracing::warn!(%error, "could not look for work");
                    self.timing.look
                });
                next.insert(lane, Instant::now() + wait);
            }
        }
    }

    /// Takes over what lost servers left, as far as there are places.
    async fn recover(self: &Arc<Self>) -> Result<(), TaskError> {
        for lane in Lane::ALL {
            let free = self.places.free(lane);
            if free == 0 {
                continue;
            }
            for task in self.store.take_over(&self.server, lane, free).await? {
                tracing::warn!(task = %task.owned.id, "taking over a task");
                self.run(task, lane);
            }
        }
        Ok(())
    }

    /// Fills the free places of a lane, and tells how long until it is worth looking again.
    async fn claim(self: &Arc<Self>, lane: Lane) -> Result<Duration, TaskError> {
        if self.places.free(lane) == 0 {
            // The next place that becomes free rings.
            return Ok(self.timing.look);
        }
        let due = self.store.due(lane).await?;
        let ready: HashSet<String> = due
            .workspaces
            .iter()
            .filter(|(_, at)| *at <= due.now_ms)
            .map(|(workspace, _)| workspace.clone())
            .collect();
        let (mut full, mut short) = (false, false);
        for (workspace, places) in self.places.share_out(lane, &ready) {
            let tasks = self
                .store
                .take(&self.server, lane, &workspace, places)
                .await?;
            full |= tasks.len() == places;
            short |= tasks.len() < places;
            for task in tasks {
                self.run(task, lane);
            }
        }
        if full && short {
            // Some had less than their places and some may have more: deal out what is left.
            self.store.bell().ring(lane);
        }
        let later = due.workspaces.iter().map(|(_, at)| at - due.now_ms);
        let soonest = later
            .filter(|ms| *ms > 0)
            .filter_map(|ms| u64::try_from(ms).ok())
            .min();
        Ok(soonest.map_or(self.timing.look, |ms| {
            Duration::from_millis(ms).min(self.timing.look)
        }))
    }

    fn run(self: &Arc<Self>, task: Task, lane: Lane) {
        let place = self.places.take(lane, &task.workspace);
        let work = self.hold(task, self.places.limits(lane).time);
        let me = self.clone();
        self.tasks.spawn(async move {
            me.carry_out(&work).await;
            me.running().remove(&work.task.owned.id);
            drop(place);
            me.store.bell().ring(lane);
        });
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

    async fn keep_beating(self: Arc<Self>) {
        let mut heard = Instant::now();
        loop {
            tokio::select! {
                () = self.closed.cancelled() => return,
                () = self.store.bell().stops() => {}
                () = sleep(self.timing.beat) => {}
            }
            match timeout(LEASE, self.beat()).await {
                Ok(Ok(())) => heard = Instant::now(),
                Ok(Err(error)) => tracing::warn!(%error, "could not give a sign of life"),
                Err(_) => tracing::warn!("the database did not answer a sign of life"),
            }
            if heard.elapsed() >= LEASE {
                // Our leases are over: whatever still runs here may be running elsewhere too.
                self.halt_all(Halt::Lost);
            }
        }
    }

    async fn beat(self: &Arc<Self>) -> Result<(), TaskError> {
        // What is taken while we ask is not expected in the answer.
        let before: Vec<(String, i64)> = self
            .running()
            .iter()
            .map(|(id, running)| (id.clone(), running.generation))
            .collect();
        let held: HashMap<String, (i64, bool)> = self
            .store
            .beat(&self.server)
            .await?
            .into_iter()
            .map(|beat| (beat.owned.id, (beat.owned.generation, beat.stop)))
            .collect();
        for (id, generation) in before {
            let mut running = self.running();
            let Some(task) = running.get_mut(&id) else {
                continue;
            };
            match held.get(&id) {
                Some((held, stop)) if *held == generation => {
                    task.missed = 0;
                    if *stop {
                        halt(task, Halt::Stopped);
                    }
                }
                // Once may be a task that is just ending.
                _ => task.missed += 1,
            }
            if task.missed > 1 {
                halt(task, Halt::Lost);
            }
        }
        let broken: Vec<Owned> = self.broken().drain(..).collect();
        for owned in broken {
            if let Err(error @ TaskError::Store(_)) = self.store.let_go(&owned, true).await {
                self.broken().push(owned);
                return Err(error);
            }
        }
        for (task, why) in self.store.take_abandoned(&self.server).await? {
            let work = self.hold(task, self.timing.grace);
            let me = self.clone();
            self.tasks.spawn(async move {
                if let Some(executor) = me.executor(work.task.kind) {
                    let ended = executor.give_up(&work, why.reason()).await;
                    me.settle(&work, ended).await;
                }
                me.running().remove(&work.task.owned.id);
            });
        }
        Ok(())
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
