//! One run of an agent: ask the model, pass its text on as it comes, and finish with what was said and what it cost. Every run is
//! bounded in time and in tokens; a failure is an event, never a hang.

use std::time::Duration;

use futures_util::{Stream, StreamExt, stream};
use serde::Serialize;

use crate::model::{Message, Model, ModelEvent, ModelRequest, Usage};

/// The bounds of one run.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_output_tokens: u32,
    /// The whole run, from the first request to the last word.
    pub timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_output_tokens: 4096,
            timeout: Duration::from_mins(2),
        }
    }
}

/// What a run tells its caller, in order: `Started`, any number of `Delta`, then exactly one of `Completed` and `Failed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunEvent {
    Started { model: String },
    Delta { text: String },
    Completed { text: String, usage: Usage },
    Failed { reason: String },
}

enum Phase {
    Opening(Vec<Message>),
    Streaming {
        events: crate::model::ModelStream,
        said: String,
    },
    Over,
}

/// Runs `model` over `history` (the conversation so far, ending with what the person just said).
pub fn run(
    model: &dyn Model,
    history: Vec<Message>,
    limits: Limits,
) -> impl Stream<Item = RunEvent> + Send + '_ {
    let deadline = tokio::time::Instant::now() + limits.timeout;
    stream::unfold(Phase::Opening(history), move |phase| async move {
        match phase {
            Phase::Over => None,
            Phase::Opening(history) => {
                let events = model.stream(ModelRequest {
                    messages: history,
                    max_output_tokens: limits.max_output_tokens,
                });
                Some((
                    RunEvent::Started {
                        model: model.name().to_owned(),
                    },
                    Phase::Streaming {
                        events,
                        said: String::new(),
                    },
                ))
            }
            Phase::Streaming {
                mut events,
                mut said,
            } => {
                let next = tokio::time::timeout_at(deadline, events.next()).await;
                match next {
                    Err(_) => Some((
                        RunEvent::Failed {
                            reason: "the run took longer than its time limit".into(),
                        },
                        Phase::Over,
                    )),
                    Ok(None) => Some((
                        RunEvent::Failed {
                            reason: "the model stopped without finishing".into(),
                        },
                        Phase::Over,
                    )),
                    Ok(Some(Err(e))) => Some((
                        RunEvent::Failed {
                            reason: e.to_string(),
                        },
                        Phase::Over,
                    )),
                    Ok(Some(Ok(ModelEvent::Delta(text)))) => {
                        said.push_str(&text);
                        Some((RunEvent::Delta { text }, Phase::Streaming { events, said }))
                    }
                    Ok(Some(Ok(ModelEvent::Done(usage)))) => {
                        Some((RunEvent::Completed { text: said, usage }, Phase::Over))
                    }
                }
            }
        }
    })
}

/// What a run's events add up to, for a caller that does not stream.
#[must_use]
pub fn outcome(events: &[RunEvent]) -> Option<&RunEvent> {
    events
        .iter()
        .find(|e| matches!(e, RunEvent::Completed { .. } | RunEvent::Failed { .. }))
}
