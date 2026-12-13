//! Choose one action using only persisted execution state.
//! The store calls this inside its transaction, before the executor runs the action.

use loamz_agents_runtime::End;

use crate::{
    session::{ExecState, Operation, Standing, Unread},
    tool::Recovery,
};

const MAX_PARALLEL_READS: usize = 4;
const MAX_AUTOMATIC_ATTEMPTS: i64 = 3;

/// Why a call must be answered without executing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Refused,     // First attempt declined
    NotRepeated, // Retry declined, earlier outcome unknown
    MemoryGone,  // Interpreter state lost
}

/// One action selected from the saved execution state.
#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Think(Vec<Operation>), // Ask the model while these calls wait
    Call(Vec<Operation>),  // Run a batch of reads or one other call
    Check(Operation),      // Look up the outcome of a previous attempt
    Doubt(Operation),      // Ask the user whether to retry
    Tell(Operation, Told), // Report a skipped call to the model
}

#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Do(Todo),
    End(End),
}

/// Process the first actionable operation in request order. Waiting for one
/// approval does not block independent work.
#[must_use]
pub fn next(state: &ExecState) -> Next {
    for operation in &state.open {
        let action = match operation.standing {
            Standing::Approval | Standing::Unsure => continue,
            Standing::Started => recover_interrupted_call(operation, state),
            Standing::Asked | Standing::Approved => schedule_call(operation, state),
            Standing::Refused => report_refusal(operation),
        };
        return Next::Do(action);
    }

    // A new message can interrupt an approval wait. Partial tool results alone cannot.
    match (state.unread, state.open.is_empty()) {
        (Unread::News, _) | (Unread::Answers, true) => Next::Do(Todo::Think(state.open.clone())),
        (_, false) => Next::End(End::Waiting),
        (Unread::Nothing, true) => Next::End(End::Done),
    }
}

fn recover_interrupted_call(operation: &Operation, state: &ExecState) -> Todo {
    let attempts_remaining = operation.tries < MAX_AUTOMATIC_ATTEMPTS;
    match operation.recovery {
        Recovery::Retry => schedule_call(operation, state),
        Recovery::RetrySameId if attempts_remaining => Todo::Call(vec![operation.clone()]),
        Recovery::Check if attempts_remaining => Todo::Check(operation.clone()),
        Recovery::Interpreter => Todo::Tell(operation.clone(), Told::MemoryGone),
        Recovery::RetrySameId | Recovery::Check | Recovery::Ask => Todo::Doubt(operation.clone()),
    }
}

fn report_refusal(operation: &Operation) -> Todo {
    // After an earlier attempt the side effect may already have happened.
    let reason = if operation.tries > 0 {
        Told::NotRepeated
    } else {
        Told::Refused
    };
    Todo::Tell(operation.clone(), reason)
}

fn schedule_call(operation: &Operation, state: &ExecState) -> Todo {
    if operation.recovery != Recovery::Retry {
        return Todo::Call(vec![operation.clone()]);
    }

    // Batch reads only up to the first write or refusal to preserve ordering.
    let reads = state
        .open
        .iter()
        .filter(|call| !call.standing.waits())
        .take_while(|call| call.recovery == Recovery::Retry && call.standing != Standing::Refused)
        .take(MAX_PARALLEL_READS)
        .cloned()
        .collect();
    Todo::Call(reads)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::model::ToolCall;

    fn operation(id: &str, standing: Standing, recovery: Recovery, tries: i64) -> Operation {
        Operation {
            id: id.into(),
            call: ToolCall {
                id: id.into(),
                name: "t".into(),
                arguments: Value::Null,
            },
            standing,
            recovery,
            tool_hash: String::new(),
            tries,
        }
    }

    fn after(unread: Unread, open: &[Operation]) -> Next {
        next(&ExecState {
            unread,
            open: open.to_vec(),
        })
    }

    #[test]
    fn reads_go_together_and_anything_else_alone_and_in_order() {
        let read = |id| operation(id, Standing::Asked, Recovery::Retry, 0);
        let write = |id| operation(id, Standing::Asked, Recovery::Ask, 0);
        let waits = operation("w", Standing::Approval, Recovery::Ask, 0);
        assert_eq!(
            after(
                Unread::Nothing,
                &[waits.clone(), read("a"), read("b"), write("c"), read("d")]
            ),
            Next::Do(Todo::Call(vec![read("a"), read("b")]))
        );
        assert_eq!(
            after(Unread::Answers, &[waits, write("c"), read("d")]),
            Next::Do(Todo::Call(vec![write("c")]))
        );
    }

    #[test]
    fn a_call_left_by_a_lost_server_follows_the_rule_of_its_tool() {
        let left = |recovery, tries| {
            let pending = operation("a", Standing::Started, recovery, tries);
            (
                after(Unread::Nothing, std::slice::from_ref(&pending)),
                pending,
            )
        };
        let (next, op) = left(Recovery::Retry, 1);
        assert_eq!(next, Next::Do(Todo::Call(vec![op])));
        let (next, op) = left(Recovery::RetrySameId, 1);
        assert_eq!(next, Next::Do(Todo::Call(vec![op])));
        let (next, op) = left(Recovery::RetrySameId, 3);
        assert_eq!(next, Next::Do(Todo::Doubt(op)));
        let (next, op) = left(Recovery::Check, 1);
        assert_eq!(next, Next::Do(Todo::Check(op)));
        let (next, op) = left(Recovery::Ask, 1);
        assert_eq!(next, Next::Do(Todo::Doubt(op)));
        let (next, op) = left(Recovery::Interpreter, 1);
        assert_eq!(next, Next::Do(Todo::Tell(op, Told::MemoryGone)));
    }

    #[test]
    fn a_read_batch_stops_at_four_or_at_the_next_refusal() {
        let reads: Vec<_> = (0..5)
            .map(|index| operation(&index.to_string(), Standing::Asked, Recovery::Retry, 0))
            .collect();
        assert_eq!(
            after(Unread::Nothing, &reads),
            Next::Do(Todo::Call(reads[..4].to_vec()))
        );

        let refused = operation("denied", Standing::Refused, Recovery::Retry, 0);
        let open = [reads[0].clone(), refused, reads[1].clone()];
        assert_eq!(
            after(Unread::News, &open),
            Next::Do(Todo::Call(vec![reads[0].clone()]))
        );
    }

    #[test]
    fn refusing_a_retry_does_not_claim_the_first_attempt_failed() {
        for (attempts, reason) in [(0, Told::Refused), (1, Told::NotRepeated)] {
            let refused = operation("write", Standing::Refused, Recovery::Ask, attempts);
            let next = after(Unread::News, std::slice::from_ref(&refused));
            assert_eq!(next, Next::Do(Todo::Tell(refused, reason)));
        }
    }

    #[test]
    fn while_a_person_decides_only_news_makes_it_think() {
        let waits = [operation("w", Standing::Approval, Recovery::Ask, 0)];
        assert_eq!(after(Unread::Answers, &waits), Next::End(End::Waiting));
        assert_eq!(
            after(Unread::News, &waits),
            Next::Do(Todo::Think(waits.to_vec()))
        );
        assert_eq!(after(Unread::Answers, &[]), Next::Do(Todo::Think(vec![])));
        assert_eq!(after(Unread::Nothing, &[]), Next::End(End::Done));
    }
}
