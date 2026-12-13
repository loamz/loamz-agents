//! What a turn tells whoever watches, as it happens.

use loamz_agents_runtime::{Live, State};
use serde_json::{Value, json};

use crate::{model::Usage, session::Entry};

#[derive(Clone, Debug, PartialEq)]
pub enum Event<'a> {
    Started {
        run: &'a str,
        model: &'a str,
    },
    Reset,            // Discard unsaved text after worker takeover
    Taken(&'a Entry), // Incoming message committed to the session
    Delta {
        text: &'a str,
    },
    ToolStarted {
        id: &'a str,
        name: &'a str,
        arguments: &'a Value,
    },
    ToolFinished {
        id: &'a str,
        name: &'a str,
        ok: bool,
        output: &'a str,
    },
    Completed {
        text: &'a str,
        usage: Usage,
    },
    Waiting, // Paused for a human decision
    Failed {
        reason: &'a str,
    },
}

impl Event<'_> {
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Started { .. } => "run.started",
            Self::Reset => "message.reset",
            Self::Taken(_) => "message.taken",
            Self::Delta { .. } => "message.delta",
            Self::ToolStarted { .. } => "tool.started",
            Self::ToolFinished { .. } => "tool.finished",
            Self::Completed { .. } => "run.completed",
            Self::Waiting => "run.waiting",
            Self::Failed { .. } => "run.failed",
        }
    }

    #[must_use]
    pub fn data(&self) -> String {
        let mut data = match self {
            Self::Started { run, model } => json!({"run_id": run, "model": model}),
            Self::Reset | Self::Waiting => json!({}),
            Self::Taken(entry) => {
                let files: Vec<&str> = entry.files.iter().map(|f| f.path.as_str()).collect();
                json!({"id": entry.id, "cause": entry.cause.as_str(), "text": entry.message.text, "files": files, "created_ms": entry.at_ms})
            }
            Self::Delta { text } => json!({"text": text}),
            Self::ToolStarted {
                id,
                name,
                arguments,
            } => json!({"id": id, "name": name, "arguments": arguments}),
            Self::ToolFinished {
                id,
                name,
                ok,
                output,
            } => json!({"id": id, "name": name, "ok": ok, "output": output}),
            Self::Completed { text, usage } => {
                json!({"text": text, "input_tokens": usage.input_tokens, "cached_tokens": usage.cached_tokens, "output_tokens": usage.output_tokens})
            }
            Self::Failed { reason } => json!({"reason": reason}),
        };
        data["type"] = self.kind().into();
        data.to_string()
    }
}

impl<'a> Event<'a> {
    pub(crate) fn publish(&self, live: &Live) {
        live.push(self.kind(), self.data());
    }

    pub(crate) fn terminal(state: State, reason: &'a str, text: &'a str, usage: Usage) -> Self {
        match state {
            State::Done => Self::Completed { text, usage },
            State::Waiting => Self::Waiting,
            _ => Self::Failed { reason },
        }
    }
}
