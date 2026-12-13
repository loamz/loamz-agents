//! The tools an agent has for its own session: to be woken later, and to write down what it must not forget.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::tool::{Answer, Later, Rules, Tool, ToolError, ToolSpec};

const MINUTE_MS: i64 = 60 * 1000;
const MINUTES_PER_YEAR: i64 = 366 * 24 * 60;
const MAX_NOTES_BYTES: usize = 8 * 1024;
const MAX_WAKE_BYTES: usize = 2 * 1024;

/// Changes nothing outside the session, and what it changes is saved with its answer: it can always be run again.
const SESSION_ONLY: Rules = Rules::READ;

pub struct WakeMe;

#[async_trait]
impl Tool for WakeMe {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "wake_me".into(),
            description: "Wakes you up once, later, with a message from yourself. Finish your turn afterwards; you will be woken then.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "in_minutes": {"type": "integer", "minimum": 1, "maximum": MINUTES_PER_YEAR},
                    "message": {"type": "string", "description": "What you want to be told then: what to do, and what you need to know for it."}
                },
                "required": ["in_minutes", "message"],
                "additionalProperties": false
            }),
        }
    }

    fn rules(&self) -> Rules {
        SESSION_ONLY
    }

    async fn call(&self, _: &str, arguments: Value) -> Result<Answer, ToolError> {
        let minutes = arguments["in_minutes"]
            .as_i64()
            .filter(|m| (1..=MINUTES_PER_YEAR).contains(m))
            .ok_or_else(|| {
                ToolError::Failed("in_minutes is a whole number from 1 to 527040".into())
            })?;
        let body = arguments["message"]
            .as_str()
            .filter(|m| !m.trim().is_empty() && m.len() <= MAX_WAKE_BYTES)
            .ok_or_else(|| ToolError::Failed("give a message of up to 2 KB".into()))?;
        let mut answer = Answer::from(format!("You will be woken in {minutes} minutes."));
        answer.wake = Some(Later {
            in_ms: minutes * MINUTE_MS,
            body: body.to_owned(),
        });
        Ok(answer)
    }
}

pub struct WriteNotes;

#[async_trait]
impl Tool for WriteNotes {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "write_notes".into(),
            description: "Replaces your notes. You see them every time you are woken, however long ago you wrote them, so keep in them what you must not forget.".into(),
            parameters: json!({
                "type": "object",
                "properties": {"notes": {"type": "string", "description": "All your notes from now on, at most 8 KB."}},
                "required": ["notes"],
                "additionalProperties": false
            }),
        }
    }

    fn rules(&self) -> Rules {
        SESSION_ONLY
    }

    async fn call(&self, _: &str, arguments: Value) -> Result<Answer, ToolError> {
        let notes = arguments["notes"]
            .as_str()
            .filter(|n| n.len() <= MAX_NOTES_BYTES)
            .ok_or_else(|| ToolError::Failed("give your notes as text of up to 8 KB".into()))?;
        let mut answer = Answer::from("Written down.".to_owned());
        answer.notes = Some(notes.to_owned());
        Ok(answer)
    }
}
