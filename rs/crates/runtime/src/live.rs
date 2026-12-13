//! What is happening right now, for whoever watches: the text of an answer as it is written, a tool that starts. It is only in
//! memory; what is worth keeping is saved by whoever does the work.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use tokio::sync::watch;

/// How much is kept for watchers who are behind. Beyond it the oldest goes; they read what was saved instead.
const MAX_BYTES: usize = 1024 * 1024;

/// One thing that happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Goes up all the time, also when another server takes over, so "after this one" always means the same.
    pub id: i64,
    pub kind: &'static str,
    pub data: Arc<str>,
}

#[derive(Default)]
struct Buffer {
    /// The first checkpoint sets the lower bound for replay.
    initialized: bool,
    parts: VecDeque<Part>,
    bytes: usize,
    /// The id of the newest part.
    last: i64,
    /// Watchers before this position must reload durable history.
    evicted_through: i64,
}

impl Buffer {
    fn append(&mut self, kind: &'static str, data: Arc<str>) {
        self.last += 1;
        self.bytes += data.len();
        let id = self.last;
        self.parts.push_back(Part { id, kind, data });
        while self.bytes > MAX_BYTES {
            let Some(old) = self.parts.pop_front() else {
                break;
            };
            self.bytes -= old.data.len();
            self.evicted_through = old.id;
        }
    }
}

type Names = Mutex<HashMap<String, Weak<Live>>>;

/// What happens in one place, such as a session.
pub struct Live {
    buffer: Mutex<Buffer>,
    count: watch::Sender<u64>,
    name: String,
    names: Weak<Names>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Room for what happens between two saves, and for servers that take over in between.
const IDS_PER_GENERATION: i64 = 1 << 16;
const GENERATIONS_PER_CHECKPOINT: i64 = 1 << 4;

/// The last id that belongs to what was saved up to `position`: what is live comes after it.
#[must_use]
pub const fn saved_id(position: i64) -> i64 {
    position * GENERATIONS_PER_CHECKPOINT * IDS_PER_GENERATION
}

impl Live {
    /// Something was saved up to `position`, by the server that holds the task for the `generation`th time.
    pub fn at(&self, position: i64, generation: i64) {
        let base = saved_id(position)
            + generation.clamp(0, GENERATIONS_PER_CHECKPOINT - 1) * IDS_PER_GENERATION;
        let mut buffer = lock(&self.buffer);
        if !buffer.initialized {
            buffer.initialized = true;
            // What happened before was never here: whoever has not seen it reads what was saved.
            buffer.evicted_through = saved_id(position);
        }
        buffer.last = buffer.last.max(base);
    }

    pub fn push(&self, kind: &'static str, data: impl Into<Arc<str>>) {
        let data = data.into();
        let mut buffer = lock(&self.buffer);
        buffer.append(kind, data);
        drop(buffer);
        self.count.send_modify(|n| *n += 1);
    }

    /// Everything after the part with this id, and then what comes.
    #[must_use]
    pub fn watch(self: &Arc<Self>, after: i64) -> Watch {
        Watch {
            count: self.count.subscribe(),
            live: self.clone(),
            seen: after,
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Some(names) = self.names.upgrade() {
            let mut names = lock(&names);
            // Somebody may have made a new one under this name in the meantime.
            if names.get(&self.name).is_some_and(|w| w.strong_count() == 0) {
                names.remove(&self.name);
            }
        }
    }
}

/// What a watcher gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    Parts(Vec<Part>),
    /// Some parts are gone: read what was saved, then go on from here.
    Behind,
}

/// One watcher. A slow one holds nobody up.
pub struct Watch {
    live: Arc<Live>,
    count: watch::Receiver<u64>,
    seen: i64,
}

impl Watch {
    /// The id of the last part it was given, or of the last one that is gone.
    #[must_use]
    pub const fn seen(&self) -> i64 {
        self.seen
    }

    /// Waits until there is something new.
    pub async fn next(&mut self) -> Seen {
        loop {
            self.count.borrow_and_update();
            if let Some(seen) = self.read_available() {
                return seen;
            }
            // The sender is in `live`, which is held here: it cannot be gone.
            let _ = self.count.changed().await;
        }
    }

    fn read_available(&mut self) -> Option<Seen> {
        let buffer = lock(&self.live.buffer);
        if buffer.evicted_through > self.seen {
            self.seen = buffer.evicted_through;
            return Some(Seen::Behind);
        }
        let new: Vec<Part> = buffer
            .parts
            .iter()
            .skip_while(|p| p.id <= self.seen)
            .cloned()
            .collect();
        self.seen = new.last()?.id;
        Some(Seen::Parts(new))
    }
}

/// Every place that something happens in or that somebody watches.
#[derive(Clone, Default)]
pub struct Lives(Arc<Names>);

impl Lives {
    #[must_use]
    pub fn of(&self, name: &str) -> Arc<Live> {
        let mut names = lock(&self.0);
        if let Some(live) = names.get(name).and_then(Weak::upgrade) {
            return live;
        }
        let live = Arc::new(Live {
            buffer: Mutex::default(),
            count: watch::Sender::new(0),
            name: name.to_owned(),
            names: Arc::downgrade(&self.0),
        });
        names.insert(name.to_owned(), Arc::downgrade(&live));
        live
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(seen: Seen) -> Vec<String> {
        match seen {
            Seen::Parts(parts) => parts.iter().map(|p| p.data.to_string()).collect(),
            Seen::Behind => vec!["behind".into()],
        }
    }

    #[tokio::test]
    async fn a_watcher_goes_on_where_it_was_also_on_another_server() {
        let first = Lives::default().of("s");
        first.at(3, 1);
        first.push("delta", "a");
        first.push("delta", "b");
        let mut watch = first.watch(saved_id(3));
        assert_eq!(texts(watch.next().await), ["a", "b"]);
        let seen = watch.seen;

        let second = Lives::default().of("s");
        second.at(3, 2);
        second.push("reset", "c");
        assert_eq!(texts(second.watch(seen).next().await), ["c"]);
        second.at(4, 2);
        second.push("delta", "d");
        assert_eq!(texts(second.watch(saved_id(4)).next().await), ["d"]);

        // A server that begins at a later place does not have what came before it.
        let third = Lives::default().of("s");
        third.at(4, 3);
        assert_eq!(third.watch(seen).next().await, Seen::Behind);
    }

    #[tokio::test]
    async fn a_watcher_who_is_far_behind_is_told_and_nothing_stays_when_all_have_left() {
        let lives = Lives::default();
        let live = lives.of("s");
        let mut watch = live.watch(0);
        for _ in 0..3 {
            live.push("delta", "x".repeat(MAX_BYTES / 2));
        }
        assert_eq!(watch.next().await, Seen::Behind);
        assert_eq!(texts(watch.next().await).len(), 2);
        drop((live, watch));
        assert!(lock(&lives.0).is_empty());
    }
}
