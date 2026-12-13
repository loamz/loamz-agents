//! Coordinate durable starts, live events and recovery for tool operations.

use crate::{
    Event, Operation, Recovery, Step,
    tool::{CallStatus, request_retry_approval},
};

use super::{Turn, TurnError, within_deadline};

impl Turn<'_> {
    pub(super) async fn execute_tools(&self, operations: &[Operation]) -> Result<Step, TurnError> {
        for operation in operations {
            if let Some(changed) = self.tools.renew_approval_if_changed(operation) {
                return Ok(Step::Ask(changed));
            }
        }

        // Only repeatable reads may run together. Record a single write before
        // invoking the tool so a replacement worker knows it may have happened.
        if let [operation] = operations
            && operation.recovery != Recovery::Retry
        {
            let started = self
                .executor
                .store
                .start(&self.work.task.owned, &operation.id)
                .await?;
            if !started {
                return Err(TurnError::Stopped);
            }
        }

        for operation in operations {
            let call = &operation.call;
            Event::ToolStarted {
                id: &call.id,
                name: &call.name,
                arguments: &call.arguments,
            }
            .publish(self.live);
        }

        let calls = self
            .tools
            .execute_batch(operations, self.agent.limits.tool_timeout);
        let Some(answers) = within_deadline(self.work, calls).await? else {
            // The saved operation is still Started. Let the usual recovery policy decide.
            return Ok(Step::Look);
        };

        for (operation, answer) in operations.iter().zip(&answers) {
            Event::ToolFinished {
                id: &operation.call.id,
                name: &operation.call.name,
                ok: !answer.failed,
                output: &answer.output.text,
            }
            .publish(self.live);
        }
        Ok(Step::Answered(answers))
    }

    pub(super) async fn recover_operation(&self, operation: Operation) -> Result<Step, TurnError> {
        let check = self
            .tools
            .check_outcome(&operation, self.agent.limits.tool_timeout);
        match within_deadline(self.work, check).await? {
            CallStatus::Completed(answer) => Ok(Step::Answered(vec![*answer])),
            CallStatus::NotExecuted => self.execute_tools(&[operation]).await,
            CallStatus::Unknown => Ok(request_retry_approval(operation)),
        }
    }
}
