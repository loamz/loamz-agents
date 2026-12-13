//! Retain user facts across incremental summaries and occasional rewrites.

use std::collections::HashSet;

use crate::{Cause, Entry, Role};

use super::text_tokens;

const MAX_VERBATIM_BYTES: usize = 400;

pub(super) fn summary_budget(context_limit: usize) -> usize {
    (context_limit / 5).min(4000)
}

#[must_use]
pub(super) fn exceeds_budget(memory: &str, context_limit: usize) -> bool {
    text_tokens(memory) > summary_budget(context_limit)
}

/// Normalize numeric separators so 2,100 and 2100 compare equally.
fn numeric_identifiers(text: &str) -> HashSet<String> {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        let inside = plain.ends_with(|c: char| c.is_ascii_digit())
            && rest.peek().is_some_and(char::is_ascii_digit);
        if !(matches!(c, '.' | ',') && inside) {
            plain.push(c);
        }
    }
    plain
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.contains(|c: char| c.is_ascii_digit()))
        .map(str::to_owned)
        .collect()
}

/// Reject a rewrite that loses more than half the numbers or nearly all the text.
pub(super) fn validate_rewrite(memory: &str, response: &str, context_limit: usize) -> String {
    let original_numbers = numeric_identifiers(memory);
    let remaining_numbers = numeric_identifiers(response);
    let retained_count = original_numbers.intersection(&remaining_numbers).count();
    let response = response.trim();
    if retained_count * 2 >= original_numbers.len()
        && (memory.len() / 8..memory.len()).contains(&response.len())
    {
        return response.to_owned();
    }
    // A rejected rewrite keeps the original until it exceeds twice its budget.
    if text_tokens(memory) <= summary_budget(context_limit) * 2 {
        return memory.to_owned();
    }
    let mut rest = memory;
    while exceeds_budget(rest, context_limit) {
        let Some((_, newer)) = rest.split_once('\n') else {
            break;
        };
        rest = newer;
    }
    rest.to_owned()
}

/// Later lines carry corrections. Keep short user messages verbatim if the
/// model omitted a number that is absent from all previous notes.
pub(super) fn append_facts(memory: &str, response: &str, older: &[Entry]) -> String {
    let response = response.trim();
    let nothing = response
        .trim_end_matches('.')
        .eq_ignore_ascii_case("nothing");
    let mut lines: Vec<&str> = vec![memory];
    if !nothing {
        lines.push(response);
    }
    let mut known: HashSet<String> = lines
        .iter()
        .flat_map(|text| numeric_identifiers(text))
        .collect();
    for Entry { cause, message, .. } in older {
        let text = message.text.trim();
        if *cause != Cause::Message || message.role != Role::User || text.len() > MAX_VERBATIM_BYTES
        {
            continue;
        }
        let given = numeric_identifiers(text);
        if !given.is_subset(&known) {
            lines.push(text);
            known.extend(given);
        }
    }
    lines.retain(|text| !text.is_empty());
    lines.join("\n")
}
