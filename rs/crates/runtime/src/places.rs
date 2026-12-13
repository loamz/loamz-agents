//! How many tasks run at once on this server, and whose turn it is. Each lane has places of its own, so a burst in one does not hold
//! up another, and no workspace takes more than its share of a lane while others wait.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Where a task waits. Chats wait only for chats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    Chat,
    Background,
    Import,
}

impl Lane {
    pub const ALL: [Self; 3] = [Self::Chat, Self::Background, Self::Import];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Background => "background",
            Self::Import => "import",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.as_str() == text)
    }
}

/// The size of a lane on this server.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub places: usize,
    /// How long one task of it may run.
    pub time: Duration,
}

impl Limits {
    /// What one workspace may hold: a quarter, and at least two.
    const fn share(self) -> usize {
        let quarter = self.places / 4;
        if quarter < 2 { 2 } else { quarter }
    }
}

// Sorting by the last allocation, then by workspace name, makes ties
// deterministic even when the set of waiting workspaces is unordered.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Allocation<'a> {
    last_served: u64,
    workspace: &'a str,
    remaining_capacity: usize,
    assigned: usize,
}

#[derive(Default)]
struct Used {
    by_workspace: HashMap<(Lane, String), usize>,
    /// When a workspace was last given a place, as a count that only goes up.
    served: HashMap<(Lane, String), u64>,
    turns: u64,
}

#[derive(Clone)]
pub struct Places {
    chat: Limits,
    background: Limits,
    import: Limits,
    used: Arc<Mutex<Used>>,
}

/// A place that is taken until this is dropped.
pub struct Place {
    used: Arc<Mutex<Used>>,
    key: (Lane, String),
}

fn lock(used: &Mutex<Used>) -> MutexGuard<'_, Used> {
    // The counts are whole numbers changed in one go: a panic elsewhere cannot leave them half done.
    used.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut used = lock(&self.used);
        if let Some(count) = used.by_workspace.get_mut(&self.key) {
            *count -= 1;
            if *count == 0 {
                used.by_workspace.remove(&self.key);
            }
        }
    }
}

impl Places {
    #[must_use]
    pub fn new(chat: Limits, background: Limits, import: Limits) -> Self {
        Self {
            chat,
            background,
            import,
            used: Arc::default(),
        }
    }

    #[must_use]
    pub const fn limits(&self, lane: Lane) -> Limits {
        match lane {
            Lane::Chat => self.chat,
            Lane::Background => self.background,
            Lane::Import => self.import,
        }
    }

    #[must_use]
    pub fn free(&self, lane: Lane) -> usize {
        let taken: usize = lock(&self.used)
            .by_workspace
            .iter()
            .filter(|((l, _), _)| *l == lane)
            .map(|(_, count)| count)
            .sum();
        self.limits(lane).places.saturating_sub(taken)
    }

    pub(crate) fn take(&self, lane: Lane, workspace: &str) -> Place {
        let key = (lane, workspace.to_owned());
        let mut used = lock(&self.used);
        used.turns += 1;
        let turn = used.turns;
        *used.by_workspace.entry(key.clone()).or_default() += 1;
        used.served.insert(key.clone(), turn);
        Place {
            used: self.used.clone(),
            key,
        }
    }

    /// How many of the free places each waiting workspace gets: one each in turn, starting with the one served longest ago, until the
    /// places are gone or every workspace has its share.
    pub(crate) fn share_out(&self, lane: Lane, waiting: &HashSet<String>) -> Vec<(String, usize)> {
        let mut free = self.free(lane);
        let share = self.limits(lane).share();
        let mut used = lock(&self.used);
        used.served
            .retain(|(l, workspace), _| *l != lane || waiting.contains(workspace));
        let mut allocations: Vec<Allocation> = waiting
            .iter()
            .map(|workspace| {
                let key = (lane, workspace.clone());
                let held = used.by_workspace.get(&key).copied().unwrap_or_default();
                let served = used.served.get(&key).copied().unwrap_or_default();
                Allocation {
                    last_served: served,
                    workspace,
                    remaining_capacity: share.saturating_sub(held),
                    assigned: 0,
                }
            })
            .collect();
        allocations.sort_unstable();
        while free > 0 {
            let before = free;
            for allocation in &mut allocations {
                if free == 0 {
                    break;
                }
                if allocation.remaining_capacity > 0 {
                    allocation.assigned += 1;
                    allocation.remaining_capacity -= 1;
                    free -= 1;
                }
            }
            if before == free {
                break;
            }
        }
        allocations
            .into_iter()
            .filter(|allocation| allocation.assigned > 0)
            .map(|allocation| (allocation.workspace.to_owned(), allocation.assigned))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(n: usize) -> Places {
        let limits = Limits {
            places: n,
            time: Duration::from_mins(1),
        };
        Places::new(limits, limits, limits)
    }

    fn waiting(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn a_busy_workspace_gets_its_share_and_the_others_get_theirs() {
        let places = places(40);
        let held: Vec<Place> = (0..9).map(|_| places.take(Lane::Chat, "busy")).collect();
        let shares: HashMap<_, _> = places
            .share_out(Lane::Chat, &waiting(&["busy", "quiet"]))
            .into_iter()
            .collect();
        assert_eq!(shares["busy"], 1, "one short of its quarter");
        assert_eq!(shares["quiet"], 10);
        drop(held);
        assert_eq!(places.free(Lane::Chat), 40);
    }

    #[test]
    fn equal_waits_share_a_partial_round_in_name_order() {
        let places = places(5);
        let waiting = waiting(&["c", "a", "b"]);
        let shares = places.share_out(Lane::Chat, &waiting);
        assert_eq!(
            shares,
            [
                ("a".to_owned(), 2),
                ("b".to_owned(), 2),
                ("c".to_owned(), 1)
            ]
        );
    }

    #[test]
    fn the_last_place_goes_to_whoever_waited_longest() {
        let places = places(4);
        let _a = places.take(Lane::Background, "a");
        let _b = places.take(Lane::Background, "b");
        let _a_again = places.take(Lane::Background, "a");
        let shares = places.share_out(Lane::Background, &waiting(&["a", "b", "new"]));
        assert_eq!(shares, [("new".to_owned(), 1)]);
        assert_eq!(places.free(Lane::Chat), 4, "lanes do not share places");
    }
}
