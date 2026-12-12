//! What a session has to do next. Decided from its execution state alone: not from the conversation, and not from what the model is
//! shown, so a summary or a long wait cannot change it.

use loamz_agents_runtime::End;

use crate::{
    session::{ExecState, Operation, Standing, Unread},
    tool::Recovery,
};

/// The most calls that run side by side.
const SIDE_BY_SIDE: usize = 4;
/// How often a call is started before a person is asked.
const MAX_TRIES: i64 = 3;

/// What a model is told of a call that will not be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Refused,
    /// It may have happened once, and a person does not want it run again.
    NotRepeated,
    /// Its Python variables are gone.
    MemoryGone,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    /// Ask the model. These calls wait for a person meanwhile.
    Think(Vec<Operation>),
    /// Make these calls: several reads together, or one of anything else.
    Call(Vec<Operation>),
    /// Find out what became of this call.
    Check(Operation),
    /// Ask a person whether to run this call again.
    Doubt(Operation),
    /// Answer this call without making it.
    Tell(Operation, Told),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Do(Todo),
    End(End),
}

#[must_use]
pub fn next(state: &ExecState) -> Next {
    for operation in &state.open {
        let op = || operation.clone();
        match operation.standing {
            Standing::Started => {
                return Next::Do(match operation.recovery {
                    Recovery::Retry => Todo::Call(reads(state)),
                    Recovery::RetrySameId if operation.tries < MAX_TRIES => Todo::Call(vec![op()]),
                    Recovery::Check if operation.tries < MAX_TRIES => Todo::Check(op()),
                    Recovery::Interpreter => Todo::Tell(op(), Told::MemoryGone),
                    Recovery::RetrySameId | Recovery::Check | Recovery::Ask => Todo::Doubt(op()),
                });
            }
            Standing::Refused => {
                let told = if operation.tries > 0 {
                    Told::NotRepeated
                } else {
                    Told::Refused
                };
                return Next::Do(Todo::Tell(op(), told));
            }
            Standing::Asked | Standing::Approved => {
                return Next::Do(Todo::Call(if operation.recovery == Recovery::Retry {
                    reads(state)
                } else {
                    vec![op()]
                }));
            }
            Standing::Approval | Standing::Unsure => {}
        }
    }
    // What is left waits for a person. The model is not asked again about half the answers, but it is when there is news.
    match (state.unread, state.open.is_empty()) {
        (Unread::News, _) | (Unread::Answers, true) => Next::Do(Todo::Think(state.open.clone())),
        (_, false) => Next::End(End::Waiting),
        (Unread::Nothing, true) => Next::End(End::Done),
    }
}

/// The first reads that can be made now, up to the first call that has to be alone.
fn reads(state: &ExecState) -> Vec<Operation> {
    state
        .open
        .iter()
        .filter(|o| !o.standing.waits())
        .take_while(|o| o.recovery == Recovery::Retry && o.standing != Standing::Refused)
        .take(SIDE_BY_SIDE)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::model::ToolCall;

    fn op(id: &str, standing: Standing, recovery: Recovery, tries: i64) -> Operation {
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
        let read = |id| op(id, Standing::Asked, Recovery::Retry, 0);
        let write = |id| op(id, Standing::Asked, Recovery::Ask, 0);
        let waits = op("w", Standing::Approval, Recovery::Ask, 0);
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
            let op = op("a", Standing::Started, recovery, tries);
            (after(Unread::Nothing, std::slice::from_ref(&op)), op)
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
    fn while_a_person_decides_only_news_makes_it_think() {
        let waits = [op("w", Standing::Approval, Recovery::Ask, 0)];
        assert_eq!(after(Unread::Answers, &waits), Next::End(End::Waiting));
        assert_eq!(
            after(Unread::News, &waits),
            Next::Do(Todo::Think(waits.to_vec()))
        );
        assert_eq!(after(Unread::Answers, &[]), Next::Do(Todo::Think(vec![])));
        assert_eq!(after(Unread::Nothing, &[]), Next::End(End::Done));
    }
}
