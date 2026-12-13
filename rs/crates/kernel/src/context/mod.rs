//! Construct the model's view without changing the session. Budgeting decides
//! which messages leave the view. Memory retains facts from those messages.

mod memory;
mod messages;
mod prompts;
mod tokens;

#[cfg(test)]
mod tests;

pub(crate) use messages::build_messages;
pub(crate) use tokens::{estimate_request_tokens, text_tokens};

use crate::model::Message;
use crate::session::Entry;

/// Summarize above 60% of the window, aiming to keep 30% as recent history.
/// The gap leaves room for subsequent turns without summarizing each one.
pub(crate) fn summary_boundary(
    entries: &[Entry],
    request_tokens: usize,
    context_limit: usize,
) -> Option<usize> {
    if request_tokens * 10 <= context_limit * 6 {
        return None;
    }
    tokens::recent_history_start(entries, context_limit * 3 / 10)
}

/// Rewriting the existing summary must never consume any more history.
/// Appending consumes precisely the entries sent for summarization.
pub(crate) enum MemoryUpdate<'a> {
    Shorten {
        previous: &'a str,
        before_history: i64,
    },
    Append {
        previous: &'a str,
        older: &'a [Entry],
    },
}

impl<'a> MemoryUpdate<'a> {
    pub(crate) fn plan(
        previous: &'a str,
        older: &'a [Entry],
        context_limit: usize,
        already_shortened: bool,
    ) -> Self {
        if !already_shortened && memory::exceeds_budget(previous, context_limit) {
            let first_sequence = older.first().map_or(0, |entry| entry.seq);
            Self::Shorten {
                previous,
                before_history: first_sequence - 1,
            }
        } else {
            Self::Append { previous, older }
        }
    }

    pub(crate) fn messages(&self, context_limit: usize) -> Vec<Message> {
        match self {
            Self::Shorten { previous, .. } => prompts::shorten_summary(previous, context_limit),
            Self::Append { older, .. } => prompts::summarize_entries(older, context_limit),
        }
    }

    pub(crate) fn apply(self, response: &str, context_limit: usize) -> (String, i64) {
        match self {
            Self::Shorten {
                previous,
                before_history,
            } => {
                let summary = memory::validate_rewrite(previous, response, context_limit);
                (summary, before_history)
            }
            Self::Append { previous, older } => {
                let last_sequence = older.last().map_or(0, |entry| entry.seq);
                let summary = memory::append_facts(previous, response, older);
                (summary, last_sequence)
            }
        }
    }
}
