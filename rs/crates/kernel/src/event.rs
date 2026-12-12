//! What a turn tells whoever watches, as it happens.

use serde_json::{Value, json};

use crate::model::Usage;

#[derive(Clone, Debug, PartialEq)]
pub enum Event<'a> {
    Started {
        run: &'a str,
        model: &'a str,
    },
    /// Another server goes on from the last saved step: forget the text shown since then.
    Reset,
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
    /// It goes on when a person has decided.
    Waiting,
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
                json!({"text": text, "input_tokens": usage.input_tokens, "output_tokens": usage.output_tokens})
            }
            Self::Failed { reason } => json!({"reason": reason}),
        };
        data["type"] = self.kind().into();
        data.to_string()
    }
}
