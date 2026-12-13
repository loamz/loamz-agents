//! Where events go. A `Topic` is a name that anything may publish to; who listens to it is in the database.

use std::fmt;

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
pub struct TopicError(pub &'static str);

/// A channel: one flat name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Topic(String);

impl Topic {
    pub fn new(name: &str) -> Result<Self, TopicError> {
        if plain(name) {
            Ok(Self(name.to_owned()))
        } else {
            Err(TopicError("a topic is 1 to 128 plain characters"))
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
