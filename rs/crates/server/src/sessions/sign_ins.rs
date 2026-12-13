//! The sign-ins of the people whose conversations are worked on here. They are only ever in memory, and no longer than the token itself
//! is good for: an agent reads what the person may read now, and stops when they have gone.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::SystemTime,
};

use crate::auth::Caller;

#[derive(Default)]
pub struct SignIns(Mutex<HashMap<String, Caller>>);

impl SignIns {
    fn people(&self) -> MutexGuard<'_, HashMap<String, Caller>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Remembers the one that lasts longest, and forgets those that are over.
    pub(crate) fn keep(&self, who: &Caller) {
        let now = SystemTime::now();
        let mut people = self.people();
        people.retain(|_, kept| kept.expires > now);
        let kept = people.entry(who.subject.clone());
        let kept = kept.or_insert_with(|| who.clone());
        if who.expires > kept.expires {
            kept.clone_from(who);
        }
    }

    pub(crate) fn of(&self, person: &str) -> Option<Caller> {
        let people = self.people();
        people
            .get(person)
            .filter(|kept| kept.expires > SystemTime::now())
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn ana(token: &str, left: u64) -> Caller {
        Caller {
            subject: "ana".into(),
            name: "Ana".into(),
            email: String::new(),
            token: token.into(),
            expires: SystemTime::now() + Duration::from_secs(left),
        }
    }

    #[test]
    fn the_longest_one_is_kept_and_one_that_is_over_is_not_given_out() {
        let kept = SignIns::default();
        kept.keep(&ana("long", 60));
        kept.keep(&ana("short", 30));
        assert_eq!(kept.of("ana").map(|who| who.token), Some("long".into()));
        assert_eq!(kept.of("bo"), None);
        let over = SignIns::default();
        over.keep(&ana("over", 0));
        assert_eq!(over.of("ana"), None);
    }
}
