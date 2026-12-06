//! Who a message is for. An address is a value and nothing more: an `Actor` names one thing that can receive (a workflow, an agent, a
//! person), a `Topic` names a channel that anything may publish to and whoever subscribed hears. Neither holds state or a list of
//! listeners; what an actor has seen is in the database, and so is who listens to a topic.

use std::{fmt, str::FromStr};

const MAX_PART: usize = 128;

/// A name part is short and plain, so an address is safe in a path, a log line and an index.
fn plain(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= MAX_PART
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'))
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct AddressError(pub &'static str);

/// One thing that can receive: what it is (`kind`, from a small known set) and which one (`key`, one per workflow, agent or person).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Actor {
    kind: String,
    key: String,
}

impl Actor {
    pub fn new(kind: &str, key: &str) -> Result<Self, AddressError> {
        if !plain(kind) {
            return Err(AddressError("an actor kind is 1 to 128 plain characters"));
        }
        if !plain(key) {
            return Err(AddressError("an actor key is 1 to 128 plain characters"));
        }
        Ok(Self {
            kind: kind.to_owned(),
            key: key.to_owned(),
        })
    }

    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.kind, self.key)
    }
}

impl FromStr for Actor {
    type Err = AddressError;

    fn from_str(text: &str) -> Result<Self, AddressError> {
        let (kind, key) = text
            .split_once('/')
            .ok_or(AddressError("an actor is written kind/key"))?;
        Self::new(kind, key)
    }
}

/// A channel: one flat name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Topic(String);

impl Topic {
    pub fn new(name: &str) -> Result<Self, AddressError> {
        if plain(name) {
            Ok(Self(name.to_owned()))
        } else {
            Err(AddressError("a topic is 1 to 128 plain characters"))
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    #[test]
    fn an_actor_round_trips_through_its_text_and_bad_names_are_refused() {
        let a = Actor::new("workflow", "w-1").expect("actor");
        assert_eq!(a.to_string(), "workflow/w-1");
        assert_eq!("workflow/w-1".parse::<Actor>(), Ok(a));
        for bad in ["", "workflow", "workflow/", "/k", "a b/c", "a/b/c", "a/ü"] {
            assert!(bad.parse::<Actor>().is_err(), "{bad}");
        }
        assert!(Actor::new("k", &"x".repeat(129)).is_err());
    }

    #[test]
    fn a_topic_is_one_plain_name() {
        assert_eq!(
            Topic::new("data.table.changed").expect("topic").name(),
            "data.table.changed"
        );
        for bad in ["", "a b", "a/b", "é"] {
            assert!(Topic::new(bad).is_err(), "{bad}");
        }
    }
}
