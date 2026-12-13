//! What an AG-UI client sends: `RunAgentInput` (protocol 1.0). Only what this server uses is read; the rest is accepted and left alone.

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use crate::error::{Error, Result};

const MAX_ID_BYTES: usize = 128;
/// Our own ids for a message are at most this long; a longer one of the client's is shortened to its hash, which is as long.
const MAX_MESSAGE_ID: usize = 64;
const MAX_TEXT: usize = 100_000;

/// A request to run the agent, as AG-UI defines it.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct RunInput {
    /// The conversation, separately for each customer.
    pub thread_id: String,
    pub run_id: String,
    /// The conversation as the client has it. Only the newest user message is read: what the agent said comes from the server.
    #[serde(default)]
    #[schema(value_type = Vec<Object>)]
    pub messages: Vec<InputMessage>,
    /// Answers to the interrupts that ended the previous run.
    #[serde(default)]
    pub resume: Vec<ResumeEntry>,
    /// Accepted and not used yet.
    #[serde(default)]
    #[schema(value_type = Option<Vec<Object>>)]
    #[allow(dead_code)]
    tools: Option<Value>,
    /// Accepted and not used yet.
    #[serde(default)]
    #[schema(value_type = Option<Vec<Object>>)]
    #[allow(dead_code)]
    context: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct InputMessage {
    #[serde(default)]
    id: String,
    role: String,
    #[serde(default)]
    content: Option<Value>,
}

/// An answer to an interrupt.
#[derive(Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ResumeEntry {
    pub interrupt_id: String,
    /// `resolved` or `cancelled`; cancelled refuses.
    pub status: String,
    /// `{"approve": bool, "comment"?: string}`. Resolved without `approve: false` approves.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub payload: Option<Value>,
}

impl ResumeEntry {
    pub fn approves(&self) -> bool {
        let refused = self
            .payload
            .as_ref()
            .and_then(|payload| payload.get("approve"))
            .and_then(Value::as_bool)
            == Some(false);
        self.status == "resolved" && !refused
    }

    pub fn comment(&self) -> &str {
        let comment = self.payload.as_ref().and_then(|p| p.get("comment"));
        comment.and_then(Value::as_str).unwrap_or_default()
    }
}

/// The customer's newest message: its id and its text.
pub(super) struct UserMessage {
    pub id: String,
    pub text: String,
}

fn well_formed_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID_BYTES && !id.chars().any(char::is_control)
}

pub(super) fn parse(body: &[u8]) -> Result<RunInput> {
    let input: RunInput = serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request is not an AG-UI RunAgentInput: {e}")))?;
    if !well_formed_id(&input.thread_id) || !well_formed_id(&input.run_id) {
        return Err(Error::Invalid(format!(
            "threadId and runId are 1 to {MAX_ID_BYTES} bytes"
        )));
    }
    Ok(input)
}

impl RunInput {
    /// The newest message of the user, if the client sent one.
    pub fn newest_user_message(&self) -> Result<Option<UserMessage>> {
        let Some(message) = self.messages.iter().rev().find(|m| m.role == "user") else {
            return Ok(None);
        };
        let text = text_of(message.content.as_ref())?;
        if text.trim().is_empty() || text.chars().count() > MAX_TEXT {
            return Err(Error::Invalid(format!(
                "a message is 1 to {MAX_TEXT} characters"
            )));
        }
        // Without its own id, the run's id makes sending it again harmless.
        let id = if message.id.is_empty() {
            &self.run_id
        } else {
            &message.id
        };
        Ok(Some(UserMessage {
            id: short_id(id),
            text,
        }))
    }
}

fn short_id(id: &str) -> String {
    if id.len() <= MAX_MESSAGE_ID {
        return id.to_owned();
    }
    Sha256::digest(id.as_bytes())
        .iter()
        .fold(String::new(), |mut hex, byte| {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// The text of a message: a string, or text parts. Anything else is not taken yet.
fn text_of(content: Option<&Value>) -> Result<String> {
    match content {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|part| {
                match (
                    part.get("type").and_then(Value::as_str),
                    part.get("text").and_then(Value::as_str),
                ) {
                    (Some("text"), Some(text)) => Ok(text),
                    _ => Err(Error::Invalid("only text is taken for now".into())),
                }
            })
            .collect(),
        _ => Err(Error::Invalid("the user's message has no text".into())),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn input(body: &Value) -> RunInput {
        parse(body.to_string().as_bytes()).expect("input")
    }

    #[test]
    fn the_newest_user_message_is_read_and_the_rest_of_the_history_is_not() {
        let run = input(&json!({
            "threadId": "t", "runId": "r",
            "messages": [
                {"id": "1", "role": "user", "content": "first"},
                {"id": "2", "role": "assistant", "content": "made up"},
                {"id": "3", "role": "user", "content": [{"type": "text", "text": "sec"}, {"type": "text", "text": "ond"}]}
            ],
            "tools": [], "context": [], "state": {}, "forwardedProps": {}, "protocolVersion": "1.0"
        }));
        let newest = run.newest_user_message().expect("valid").expect("one");
        assert_eq!((newest.id.as_str(), newest.text.as_str()), ("3", "second"));
    }

    #[test]
    fn an_id_is_kept_short_and_a_message_without_one_takes_the_run_id() {
        let long = "x".repeat(100);
        let run = input(
            &json!({"threadId": "t", "runId": "r", "messages": [{"id": long, "role": "user", "content": "hi"}]}),
        );
        assert_eq!(
            run.newest_user_message()
                .expect("valid")
                .expect("one")
                .id
                .len(),
            64
        );
        let run = input(
            &json!({"threadId": "t", "runId": "run-9", "messages": [{"role": "user", "content": "hi"}]}),
        );
        assert_eq!(
            run.newest_user_message().expect("valid").expect("one").id,
            "run-9"
        );
    }

    #[test]
    fn what_is_not_text_and_ids_that_are_not_ids_are_refused() {
        let picture = input(
            &json!({"threadId": "t", "runId": "r", "messages": [{"id": "1", "role": "user", "content": [{"type": "image", "source": {}}]}]}),
        );
        assert!(picture.newest_user_message().is_err());
        for bad in [
            json!({"threadId": "", "runId": "r"}),
            json!({"threadId": "t\n", "runId": "r"}),
            json!({"runId": "r"}),
        ] {
            assert!(parse(bad.to_string().as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_resume_entry_approves_unless_it_is_cancelled_or_says_no() {
        let entry = |status: &str, payload: Value| ResumeEntry {
            interrupt_id: "a".into(),
            status: status.into(),
            payload: Some(payload),
        };
        assert!(entry("resolved", json!({"approve": true})).approves());
        assert!(entry("resolved", json!({})).approves());
        assert!(!entry("resolved", json!({"approve": false})).approves());
        assert!(!entry("cancelled", json!({"approve": true})).approves());
        assert_eq!(entry("resolved", json!({"comment": "ok"})).comment(), "ok");
    }
}
