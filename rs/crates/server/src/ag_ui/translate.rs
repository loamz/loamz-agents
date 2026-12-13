//! Our events, as AG-UI events (protocol 1.0). Pure: it is fed what happened, in order, and says what to send.

use loamz_agents_kernel::{Entry, Role};
use loamz_agents_stores::PendingApproval;
use serde_json::{Value, json};

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ending {
    Finished,
    /// A person has to decide something: the run ends with interrupts.
    Waiting,
    Stopped,
    Failed(String),
}

/// What one of our events means for the client.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Translated {
    pub events: Vec<Value>,
    /// The saved conversation has to be sent again: what was shown since the last save is gone.
    pub snapshot: bool,
    pub end: Option<Ending>,
}

/// One run of a thread, as the client sees it. Holds only what AG-UI itself holds: the assistant message that is open.
pub(super) struct Translator {
    thread: String,
    run: String,
    open: Option<String>,
    messages: u32,
}

impl Translator {
    pub fn new(thread: &str, run: &str) -> Self {
        Self {
            thread: thread.to_owned(),
            run: run.to_owned(),
            open: None,
            messages: 0,
        }
    }

    pub fn started(&self) -> Value {
        json!({"type": "RUN_STARTED", "threadId": self.thread, "runId": self.run})
    }

    /// Ends the assistant message that is open, if one is.
    pub fn close(&mut self) -> Vec<Value> {
        self.open
            .take()
            .map(|id| json!({"type": "TEXT_MESSAGE_END", "messageId": id}))
            .into_iter()
            .collect()
    }

    fn text(&mut self, delta: &str) -> Vec<Value> {
        if delta.is_empty() {
            return Vec::new();
        }
        let mut events = Vec::new();
        let id = if let Some(id) = &self.open {
            id.clone()
        } else {
            self.messages += 1;
            let id = format!("{}-{}", self.run, self.messages);
            events
                .push(json!({"type": "TEXT_MESSAGE_START", "messageId": id, "role": "assistant"}));
            self.open = Some(id.clone());
            id
        };
        events.push(json!({"type": "TEXT_MESSAGE_CONTENT", "messageId": id, "delta": delta}));
        events
    }

    /// One of our events, by its kind and its data.
    pub fn part(&mut self, kind: &str, data: &str) -> Translated {
        let data: Value = serde_json::from_str(data).unwrap_or(Value::Null);
        let word = |key: &str| {
            data.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let mut out = Translated::default();
        match kind {
            "message.delta" => out.events = self.text(&word("text")),
            "tool.started" => {
                let id = word("id");
                let arguments = data
                    .get("arguments")
                    .map_or_else(|| "{}".to_owned(), Value::to_string);
                out.events = self.close();
                out.events.extend([
                    json!({"type": "TOOL_CALL_START", "toolCallId": id, "toolCallName": word("name")}),
                    json!({"type": "TOOL_CALL_ARGS", "toolCallId": id, "delta": arguments}),
                    json!({"type": "TOOL_CALL_END", "toolCallId": id}),
                ]);
            }
            "tool.finished" => {
                let id = word("id");
                out.events = self.close();
                out.events.push(json!({"type": "TOOL_CALL_RESULT", "messageId": format!("{id}-result"), "toolCallId": id, "content": word("output"), "role": "tool"}));
            }
            "message.reset" | "session.changed" => {
                out.events = self.close();
                out.snapshot = true;
            }
            "run.completed" => out.end = Some(Ending::Finished),
            "run.waiting" => out.end = Some(Ending::Waiting),
            "run.failed" => {
                let reason = word("reason");
                out.end = Some(if reason == "stopped" {
                    Ending::Stopped
                } else {
                    Ending::Failed(reason)
                });
            }
            // The customer's own message, and that a turn started: the client knows both.
            _ => {}
        }
        if out.end.is_some() {
            out.events.extend(self.close());
        }
        out
    }

    /// The event that ends the run. `asks` are the questions that wait, for an ending that waits.
    pub fn ended(&mut self, ending: &Ending, asks: &[PendingApproval]) -> Vec<Value> {
        let mut events = self.close();
        let finished = |outcome: Value| json!({"type": "RUN_FINISHED", "threadId": self.thread, "runId": self.run, "outcome": outcome});
        events.push(match ending {
            Ending::Finished => finished(json!({"type": "success"})),
            Ending::Stopped => finished(json!({"type": "cancelled"})),
            Ending::Waiting => {
                finished(json!({"type": "interrupt", "interrupts": interrupts(asks)}))
            }
            Ending::Failed(_) => error("the agent could not answer", "failed"),
        });
        events
    }
}

/// A run that ends before it does anything, and why.
pub(super) fn error(message: &str, code: &str) -> Value {
    json!({"type": "RUN_ERROR", "message": message, "code": code})
}

fn interrupts(asks: &[PendingApproval]) -> Vec<Value> {
    asks.iter()
        .map(|ask| {
            let mut interrupt =
                json!({"id": ask.id, "reason": "tool_approval", "message": ask.question});
            if let Some(call) = &ask.call {
                interrupt["metadata"] = json!({"tool": call.tool, "arguments": call.arguments});
            }
            interrupt
        })
        .collect()
}

/// The saved conversation, as AG-UI messages.
pub(super) fn snapshot(said: &[Entry]) -> Value {
    let messages: Vec<Value> = said
        .iter()
        .map(|entry| {
            let message = &entry.message;
            match message.role {
                Role::User => json!({"id": entry.id, "role": "user", "content": message.text}),
                Role::Tool => json!({"id": entry.id, "role": "tool", "content": message.text, "toolCallId": message.call_id.clone().unwrap_or_default()}),
                _ => {
                    let mut said = json!({"id": entry.id, "role": "assistant", "content": message.text});
                    if !message.calls.is_empty() {
                        let calls: Vec<Value> = message
                            .calls
                            .iter()
                            .map(|call| json!({"id": call.id, "type": "function", "function": {"name": call.name, "arguments": call.arguments.to_string()}}))
                            .collect();
                        said["toolCalls"] = Value::Array(calls);
                    }
                    said
                }
            }
        })
        .collect();
    json!({"type": "MESSAGES_SNAPSHOT", "messages": messages})
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn kinds(events: &[Value]) -> Vec<&str> {
        events
            .iter()
            .map(|e| e["type"].as_str().expect("type"))
            .collect()
    }

    #[test]
    fn text_is_one_message_until_a_tool_runs_and_the_run_ends_closed() {
        let mut t = Translator::new("t", "r");
        let mut sent = vec![t.started()];
        for (kind, data) in [
            ("message.taken", r#"{"id":"m","text":"hi"}"#),
            ("run.started", r#"{"run_id":"x","model":"m"}"#),
            ("message.delta", r#"{"text":"Look"}"#),
            ("message.delta", r#"{"text":"ing"}"#),
            ("message.delta", r#"{"text":""}"#),
            (
                "tool.started",
                r#"{"id":"c1","name":"loamz-data.query","arguments":{"sql":"SELECT 1"}}"#,
            ),
            (
                "tool.finished",
                r#"{"id":"c1","name":"loamz-data.query","ok":true,"output":"1"}"#,
            ),
            ("message.delta", r#"{"text":"One."}"#),
        ] {
            let out = t.part(kind, data);
            assert!(out.end.is_none());
            sent.extend(out.events);
        }
        let out = t.part("run.completed", r#"{"text":"One."}"#);
        assert_eq!(out.end, Some(Ending::Finished));
        sent.extend(out.events);
        sent.extend(t.ended(&Ending::Finished, &[]));
        assert_eq!(
            kinds(&sent),
            [
                "RUN_STARTED",
                "TEXT_MESSAGE_START",
                "TEXT_MESSAGE_CONTENT",
                "TEXT_MESSAGE_CONTENT",
                "TEXT_MESSAGE_END",
                "TOOL_CALL_START",
                "TOOL_CALL_ARGS",
                "TOOL_CALL_END",
                "TOOL_CALL_RESULT",
                "TEXT_MESSAGE_START",
                "TEXT_MESSAGE_CONTENT",
                "TEXT_MESSAGE_END",
                "RUN_FINISHED"
            ]
        );
        assert_eq!(sent[6]["delta"], r#"{"sql":"SELECT 1"}"#);
        assert_ne!(sent[1]["messageId"], sent[9]["messageId"]);
        assert_eq!(sent.last().expect("last")["outcome"]["type"], "success");
    }

    #[test]
    fn a_stop_is_cancelled_a_failure_says_nothing_of_ours_and_a_wait_lists_its_questions() {
        let mut t = Translator::new("t", "r");
        assert_eq!(
            t.part("run.failed", r#"{"reason":"stopped"}"#).end,
            Some(Ending::Stopped)
        );
        assert_eq!(
            t.ended(&Ending::Stopped, &[])[0]["outcome"]["type"],
            "cancelled"
        );
        let failed = t
            .part("run.failed", r#"{"reason":"the database said no"}"#)
            .end
            .expect("end");
        let sent = t.ended(&failed, &[]);
        assert_eq!(sent[0]["type"], "RUN_ERROR");
        assert!(!sent[0].to_string().contains("database"));
        let ask = PendingApproval {
            id: "ap1".into(),
            question: "Refund 30 EUR?".into(),
            created_ms: 0,
            call: None,
            step: None,
        };
        let sent = t.ended(&Ending::Waiting, &[ask]);
        let outcome = &sent[0]["outcome"];
        assert_eq!(
            (
                outcome["type"].as_str(),
                outcome["interrupts"][0]["id"].as_str()
            ),
            (Some("interrupt"), Some("ap1"))
        );
        assert_eq!(outcome["interrupts"][0]["reason"], "tool_approval");
    }

    #[test]
    fn a_reset_closes_the_open_message_and_asks_for_the_saved_conversation() {
        let mut t = Translator::new("t", "r");
        t.part("message.delta", r#"{"text":"half"}"#);
        let out = t.part("message.reset", "{}");
        assert!(out.snapshot);
        assert_eq!(kinds(&out.events), ["TEXT_MESSAGE_END"]);
    }
}
