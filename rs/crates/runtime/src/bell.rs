//! Rings when there may be something to do. A hint, never the truth: the truth is in the database, and a ring that is missed costs a
//! few seconds, not the work.

use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use tokio::sync::Notify;

use crate::Lane;

#[derive(Clone, Default)]
pub struct Bell(Arc<Inner>);

#[derive(Default)]
struct Inner {
    /// The lanes that rang since they were last looked at, a bit for each.
    lanes: AtomicU8,
    work: Notify,
    stop: Notify,
}

const fn bit(lane: Lane) -> u8 {
    match lane {
        Lane::Chat => 1,
        Lane::Background => 2,
        Lane::Import => 4,
    }
}

impl Bell {
    /// A task was queued in the lane, or a place or a line in it became free.
    pub fn ring(&self, lane: Lane) {
        self.0.lanes.fetch_or(bit(lane), Ordering::AcqRel);
        self.0.work.notify_one();
    }

    /// Somebody asked for a running task to stop.
    pub fn ring_stop(&self) {
        self.0.stop.notify_one();
    }

    /// The lanes that rang since the last call; waits for one.
    pub(crate) async fn rung(&self) -> Vec<Lane> {
        loop {
            self.0.work.notified().await;
            let lanes = self.0.lanes.swap(0, Ordering::AcqRel);
            if lanes != 0 {
                return Lane::ALL
                    .into_iter()
                    .filter(|lane| lanes & bit(*lane) != 0)
                    .collect();
            }
        }
    }

    pub(crate) async fn stops(&self) {
        self.0.stop.notified().await;
    }
}
