//! Invoke tools and turn definitive results into session records. A missing
//! response to a write must go through recovery before it can be retried.

use std::time::Duration;

use futures_util::future::join_all;
use tokio::time::timeout;

use super::{Answer, Outcome, Recovery, ToolError, ToolRegistry};
use crate::{Answered, Operation, Standing, Step, Told};

const MAX_RESULT_CHARS: usize = 20_000;

pub(crate) enum CallStatus {
    Completed(Box<Answered>), // Boxed: an answer is much larger than the other cases
    NotExecuted,
    Unknown,
}

impl ToolRegistry {
    /// Preserve request order even if parallel reads finish out of order.
    /// A missing write result leaves the batch unresolved.
    pub(crate) async fn execute_batch(
        &self,
        operations: &[Operation],
        limit: Duration,
    ) -> Option<Vec<Answered>> {
        let calls = operations
            .iter()
            .map(|operation| self.execute_one(operation, limit));
        let results = join_all(calls).await;
        results.into_iter().collect()
    }

    async fn execute_one(&self, operation: &Operation, limit: Duration) -> Option<Answered> {
        let name = &operation.call.name;
        let Some(tool) = self.lookup(name) else {
            return Some(failed(operation, format!("there is no tool named {name}")));
        };

        let call = tool.call(&operation.id, operation.call.arguments.clone());
        match timeout(limit, call).await {
            Ok(Ok(answer)) => Some(record_answer(operation, answer)),
            Ok(Err(ToolError::Failed(reason))) => Some(failed(operation, reason)),
            Ok(Err(ToolError::NoAnswer)) | Err(_) => {
                if operation.recovery == Recovery::Retry {
                    Some(failed(operation, "the tool did not answer in time".into()))
                } else {
                    None
                }
            }
        }
    }

    pub(crate) async fn check_outcome(&self, operation: &Operation, limit: Duration) -> CallStatus {
        let Some(tool) = self.lookup(&operation.call.name) else {
            return CallStatus::Unknown;
        };
        match timeout(limit, tool.outcome(&operation.id)).await {
            Ok(Ok(Outcome::Happened(answer))) => {
                CallStatus::Completed(Box::new(record_answer(operation, answer)))
            }
            Ok(Ok(Outcome::DidNotHappen)) => CallStatus::NotExecuted,
            Ok(Ok(Outcome::Unknown) | Err(_)) | Err(_) => CallStatus::Unknown,
        }
    }
}

pub(crate) fn request_retry_approval(operation: Operation) -> Step {
    Step::Ask(Operation {
        standing: Standing::Unsure,
        ..operation
    })
}

/// Answers a call that will not be made.
pub(crate) fn skipped_call(operation: &Operation, told: Told) -> Step {
    let reason = match told {
        Told::Refused => "A person decided that this must not run.",
        Told::NotRepeated => {
            "It is not known whether this happened, and a person decided that it must not run again."
        }
        Told::MemoryGone => {
            "This did not finish, and what was in memory (variables, files that were not saved) is gone. Start again from the original files."
        }
    };
    Step::Answered(vec![failed(operation, reason.into())])
}

fn record_answer(operation: &Operation, answer: Answer) -> Answered {
    let mut output = answer.output;
    if let Some((end, _)) = output.text.char_indices().nth(MAX_RESULT_CHARS) {
        output.text.truncate(end);
        output
            .text
            .push_str("\n[the answer was cut here: ask for less at once]");
    }
    Answered {
        operation: operation.id.clone(),
        call_id: operation.call.id.clone(),
        output,
        failed: false,
        wake: answer.wake,
        notes: answer.notes,
        request: answer.request,
    }
}

fn failed(operation: &Operation, reason: String) -> Answered {
    let mut answered = record_answer(operation, reason.into());
    answered.failed = true;
    answered
}
