//! Estimates for context management. Billing uses provider usage.

use crate::{Conversation, Entry, Message, Role};

const TOKENS_PER_ATTACHMENT: usize = 1500;

pub(crate) const fn text_tokens(text: &str) -> usize {
    text.len() / 4 + 4
}

fn message_tokens(message: &Message) -> usize {
    let mut count = text_tokens(&message.text);
    for call in &message.calls {
        count += text_tokens(&call.name) + text_tokens(&call.arguments.to_string());
    }
    count + message.attachments.len() * TOKENS_PER_ATTACHMENT
}

/// Provider counts include hidden reasoning and formatting. Estimate only
/// messages added after the last measurement, or everything on a fresh session.
pub(crate) fn estimate_request_tokens(
    instructions: &str,
    tool_tokens: usize,
    conversation: &Conversation,
) -> usize {
    let session = &conversation.session;
    let measured = session.measured;
    let (base_tokens, counted_through) = if measured.tokens > 0 {
        (
            usize::try_from(measured.tokens).unwrap_or(usize::MAX),
            measured.upto,
        )
    } else {
        let system_tokens =
            text_tokens(instructions) + text_tokens(&session.notes) + text_tokens(&session.summary);
        (system_tokens + tool_tokens, 0)
    };
    let new_tokens: usize = conversation
        .entries
        .iter()
        .filter(|entry| entry.seq > counted_through)
        .map(|entry| message_tokens(&entry.message))
        .sum();
    base_tokens + new_tokens
}

/// Always keep at least the latest message and its tool results together.
pub(super) fn recent_history_start(entries: &[Entry], budget: usize) -> Option<usize> {
    let mut used = 0;
    let mut start = entries.len();
    for (index, entry) in entries.iter().enumerate().rev() {
        used += message_tokens(&entry.message);
        if used > budget && start < entries.len() {
            break;
        }
        if entry.message.role != Role::Tool {
            start = index;
        }
    }
    (start > 0 && start < entries.len()).then_some(start)
}
