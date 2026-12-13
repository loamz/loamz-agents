//! One run of an agent: ask the model, pass its text on as it comes, run the tools it asks for, ask again with what they said, and
//! finish with the answer and what it cost. Every run is bounded in time, in tokens and in steps; a failure is an event, never a hang.

use std::{sync::Arc, time::Duration};

use futures_util::{Stream, StreamExt};
use serde::Serialize;
use serde_json::Value;

use crate::{
    model::{Message, Model, ModelEvent, ModelRequest, ToolCall, Usage},
    tool::Tool,
};

/// The bounds of one run.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Per model call.
    pub max_output_tokens: u32,
    /// The whole run, from the first request to the last word.
    pub timeout: Duration,
    /// Model calls in one run: a loop of tool calls ends here.
    pub max_steps: u32,
    /// One tool call.
    pub tool_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_output_tokens: 4096,
            timeout: Duration::from_mins(2),
            max_steps: 8,
            tool_timeout: Duration::from_mins(1),
        }
    }
}

/// What a run tells its caller, in order: `Started`, then any number of `Delta`, `ToolStarted` and `ToolFinished`, then exactly one
/// of `Completed` and `Failed`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunEvent {
    Started {
        model: String,
    },
    Delta {
        text: String,
    },
    ToolStarted {
        id: String,
        name: String,
        arguments: Value,
    },
    ToolFinished {
        id: String,
        name: String,
        ok: bool,
        output: String,
    },
    /// `text` is the final answer; `transcript` is everything the run added to the conversation, in order (the assistant's turns with
    /// their tool calls, the tools' answers, and the final answer).
    Completed {
        text: String,
        usage: Usage,
        transcript: Vec<Message>,
    },
    Failed {
        reason: String,
    },
}

fn failed(reason: &str) -> RunEvent {
    RunEvent::Failed {
        reason: reason.to_owned(),
    }
}

/// Runs `model` over `history` (the conversation so far, ending with what the person just said), with `tools` it may call.
pub fn run(
    model: Arc<dyn Model>,
    tools: Vec<Arc<dyn Tool>>,
    history: Vec<Message>,
    limits: Limits,
) -> impl Stream<Item = RunEvent> + Send {
    async_stream::stream! {
        let deadline = tokio::time::Instant::now() + limits.timeout;
        let specs: Vec<_> = tools.iter().map(|t| t.spec()).collect();
        let mut messages = history;
        let mut added: Vec<Message> = Vec::new();
        let mut usage = Usage::default();
        yield RunEvent::Started { model: model.name().to_owned() };
        for _ in 0..limits.max_steps {
            let mut events = model.stream(ModelRequest {
                conversation: String::new(),
                messages: messages.clone(),
                tools: specs.clone(),
                max_output_tokens: limits.max_output_tokens,
            });
            let mut said = String::new();
            let mut calls: Vec<ToolCall> = Vec::new();
            let mut turn_done = false;
            loop {
                match tokio::time::timeout_at(deadline, events.next()).await {
                    Err(_) => {
                        yield failed("the run took longer than its time limit");
                        return;
                    }
                    Ok(None) => break,
                    Ok(Some(Err(e))) => {
                        yield failed(&e.to_string());
                        return;
                    }
                    Ok(Some(Ok(ModelEvent::Delta(text)))) => {
                        said.push_str(&text);
                        yield RunEvent::Delta { text };
                    }
                    Ok(Some(Ok(ModelEvent::Call(call)))) => calls.push(call),
                    Ok(Some(Ok(ModelEvent::Original(_)))) => {}
                    Ok(Some(Ok(ModelEvent::Done(u)))) => {
                        usage = usage.plus(u);
                        turn_done = true;
                        break;
                    }
                }
            }
            if !turn_done {
                yield failed("the model stopped without finishing");
                return;
            }
            let turn = Message::assistant(said.clone(), calls.clone());
            messages.push(turn.clone());
            added.push(turn);
            if calls.is_empty() {
                yield RunEvent::Completed { text: said, usage, transcript: added };
                return;
            }
            for call in calls {
                yield RunEvent::ToolStarted { id: call.id.clone(), name: call.name.clone(), arguments: call.arguments.clone() };
                let outcome = match tools.iter().find(|t| t.spec().name == call.name) {
                    None => Err(format!("there is no tool named {}", call.name)),
                    Some(tool) => match tokio::time::timeout(limits.tool_timeout, tool.call(&call.id, call.arguments.clone())).await {
                        Err(_) => Err("the tool took longer than its time limit".to_owned()),
                        Ok(Err(e)) => Err(e.to_string()),
                        Ok(Ok(answer)) => Ok(answer.output),
                    },
                };
                let (ok, output, attachments) = match outcome {
                    Ok(o) => (true, o.text, o.attachments),
                    Err(e) => (false, e, Vec::new()),
                };
                // Said plainly to the model, so that it does not report a failed call as done.
                let said = if ok { output.clone() } else { format!("Error: {output}") };
                let mut answer = Message::tool(call.id.clone(), said);
                answer.failed = !ok;
                answer.attachments = attachments;
                messages.push(answer.clone());
                added.push(answer);
                yield RunEvent::ToolFinished { id: call.id, name: call.name, ok, output };
            }
        }
        yield failed("the agent used all the steps it is allowed without answering");
    }
}
