//! A lease can expire even while the executor is running. Stop local work
//! on loss of ownership so another process can resume the last checkpoint.

use super::{Running, Supervisor, halt};
use crate::{Halt, LEASE, Owned, TaskError};
use std::{collections::HashMap, sync::Arc};
use tokio::time::{Instant, sleep, timeout};

impl Supervisor {
    pub(super) async fn maintain_leases(self: Arc<Self>) {
        let mut last_renewal = Instant::now();
        loop {
            tokio::select! {
                () = self.closed.cancelled() => return,
                () = self.store.bell().stops() => {}
                () = sleep(self.timing.beat) => {}
            }
            match timeout(LEASE, self.renew_leases()).await {
                Ok(Ok(())) => last_renewal = Instant::now(),
                Ok(Err(error)) => tracing::warn!(%error, "could not give a sign of life"),
                Err(_) => tracing::warn!("the database did not answer a sign of life"),
            }
            if last_renewal.elapsed() >= LEASE {
                // Our leases are over: whatever still runs here may be running elsewhere too.
                self.halt_all(Halt::Lost);
            }
        }
    }

    pub(super) async fn renew_leases(self: &Arc<Self>) -> Result<(), TaskError> {
        // What is taken while we ask is not expected in the answer.
        let snapshot: Vec<(String, i64)> = self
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
        for (id, generation) in snapshot {
            let mut running = self.running();
            let Some(task) = running.get_mut(&id) else {
                continue;
            };
            task.check_lease(generation, held.get(&id).copied());
        }
        self.release_failed_tasks().await?;
        self.close_abandoned_tasks().await
    }

    async fn release_failed_tasks(&self) -> Result<(), TaskError> {
        let failed: Vec<Owned> = self.pending_release().drain(..).collect();
        for owned in failed {
            if let Err(error @ TaskError::Store(_)) = self.store.let_go(&owned, true).await {
                self.pending_release().push(owned);
                return Err(error);
            }
        }
        Ok(())
    }

    async fn close_abandoned_tasks(self: &Arc<Self>) -> Result<(), TaskError> {
        for (task, why) in self.store.take_abandoned(&self.server).await? {
            let work = self.hold(task, self.timing.grace);
            let supervisor = self.clone();
            self.tasks.spawn(async move {
                if let Some(executor) = supervisor.executor(work.task.kind) {
                    let ended = executor.give_up(&work, why.reason()).await;
                    supervisor.settle(&work, ended).await;
                }
                supervisor.running().remove(&work.task.owned.id);
            });
        }
        Ok(())
    }
}

impl Running {
    fn check_lease(&mut self, generation: i64, renewal: Option<(i64, bool)>) {
        match renewal {
            Some((renewed_generation, stop)) if renewed_generation == generation => {
                self.missed = 0;
                if stop {
                    halt(self, Halt::Stopped);
                }
            }
            // Once may be a task that is just ending.
            _ => self.missed += 1,
        }
        if self.missed > 1 {
            halt(self, Halt::Lost);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::watch;

    #[test]
    fn one_missed_renewal_is_tolerated_and_two_lose_the_lease() {
        let (halt, signal) = watch::channel(None);
        let mut task = Running {
            generation: 1,
            halt,
            missed: 0,
        };
        task.check_lease(1, None);
        assert_eq!(*signal.borrow(), None);
        task.check_lease(1, Some((1, false)));
        task.check_lease(1, Some((2, false)));
        assert_eq!(*signal.borrow(), None);
        task.check_lease(1, None);
        assert_eq!(*signal.borrow(), Some(Halt::Lost));
        task.check_lease(1, Some((1, true)));
        assert_eq!(*signal.borrow(), Some(Halt::Lost));
    }
}
