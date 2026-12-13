//! Recover abandoned leases before distributing available slots among workspaces.

use super::Supervisor;
use crate::{Lane, Task, TaskError};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::time::{Instant, sleep_until};

impl Supervisor {
    pub(super) async fn keep_claiming(self: Arc<Self>) {
        let now = Instant::now();
        let mut next: HashMap<Lane, Instant> = Lane::ALL.map(|lane| (lane, now)).into();
        let mut next_recovery = now;
        loop {
            let soonest = next.values().copied().fold(next_recovery, Instant::min);
            let lanes = tokio::select! {
                () = self.closing.cancelled() => return,
                lanes = self.store.bell().rung() => lanes,
                () = sleep_until(soonest) => {
                    let now = Instant::now();
                    next.iter().filter(|(_, at)| **at <= now).map(|(lane, _)| *lane).collect()
                }
            };
            if next_recovery <= Instant::now() {
                if let Err(error) = self.recover_lost_tasks().await {
                    tracing::warn!(%error, "could not look for lost tasks");
                }
                next_recovery = Instant::now() + self.timing.look;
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
    async fn recover_lost_tasks(self: &Arc<Self>) -> Result<(), TaskError> {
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
        let mut filled_all_slots = false;
        let mut had_spare_slots = false;
        for (workspace, places) in self.places.share_out(lane, &ready) {
            let tasks = self
                .store
                .take(&self.server, lane, &workspace, places)
                .await?;
            filled_all_slots |= tasks.len() == places;
            had_spare_slots |= tasks.len() < places;
            for task in tasks {
                self.run(task, lane);
            }
        }
        if filled_all_slots && had_spare_slots {
            // Another workspace may still have work for the unused slots.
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
        let supervisor = self.clone();
        self.tasks.spawn(async move {
            supervisor.carry_out(&work).await;
            supervisor.running().remove(&work.task.owned.id);
            drop(place);
            supervisor.store.bell().ring(lane);
        });
    }
}
