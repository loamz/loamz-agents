//! The tools of one turn, and how their calls are made.

use std::{collections::HashMap, sync::Arc, time::Duration};

use futures_util::future::join_all;
use sha2::{Digest as _, Sha256};
use tokio::time::timeout;

use crate::{
    agent::Agent,
    context::text_tokens,
    model::ToolCall,
    next::Told,
    session::{Answered, Operation, Standing, Step},
    tool::{Answer, Approval, Outcome, Recovery, Rules, Tool, ToolError, ToolSpec},
};

/// Up to this many characters of a tool's answer are kept.
const MAX_ANSWER: usize = 20_000;

struct Ready {
    tool: Arc<dyn Tool>,
    rules: Rules,
    hash: String,
}

pub(crate) struct Tools {
    ready: HashMap<String, Ready>,
    pub(crate) specs: Vec<ToolSpec>,
    /// What telling the model about them costs.
    pub(crate) tokens: usize,
}

/// What was found out about a call that never answered.
pub(crate) enum Checked {
    Happened(Answered),
    DidNot,
    Unknown,
}

/// Everything that a person agrees to besides the arguments: what the tool says it is, how it behaves, and as whom it runs.
fn hash(spec: &ToolSpec, rules: Rules, identity: &str) -> String {
    let mut hash = Sha256::new();
    for part in [
        spec.name.as_str(),
        &spec.description,
        &spec.parameters.to_string(),
        rules.recovery.as_str(),
        &format!("{:?}", rules.approval),
        identity,
    ] {
        hash.update(part.len().to_le_bytes());
        hash.update(part.as_bytes());
    }
    format!("{:x}", hash.finalize())
}

impl Tools {
    pub(crate) fn new(agent: &Agent) -> Self {
        let mut tools = Self {
            ready: HashMap::new(),
            specs: Vec::new(),
            tokens: 0,
        };
        for tool in &agent.tools {
            let (spec, rules) = (tool.spec(), tool.rules());
            let ready = Ready {
                hash: hash(&spec, rules, &agent.identity),
                tool: tool.clone(),
                rules,
            };
            if tools.ready.insert(spec.name.clone(), ready).is_none() {
                tools.tokens +=
                    text_tokens(&spec.description) + text_tokens(&spec.parameters.to_string());
                tools.specs.push(spec);
            }
        }
        tools
    }

    /// What the model asked for, as it will be run.
    pub(crate) fn operation(&self, call: ToolCall, ask_first: bool) -> Operation {
        let ready = self.ready.get(&call.name);
        // A tool that does not exist is answered without running anything.
        let rules = ready.map_or(Rules::READ, |r| r.rules);
        let ask = match rules.approval {
            Approval::Never => false,
            Approval::Always => true,
            Approval::ByPolicy => ask_first,
        };
        Operation {
            id: uuid::Uuid::new_v4().to_string(),
            call,
            standing: if ask {
                Standing::Approval
            } else {
                Standing::Asked
            },
            recovery: rules.recovery,
            tool_hash: ready.map(|r| r.hash.clone()).unwrap_or_default(),
            tries: 0,
        }
    }

    /// The call as a person has to decide about it again: the tool is not what it was when the call was asked for or approved.
    pub(crate) fn changed(&self, operation: &Operation) -> Option<Operation> {
        let now = self.ready.get(&operation.call.name)?;
        (now.hash != operation.tool_hash && now.rules != Rules::READ).then(|| Operation {
            standing: Standing::Approval,
            recovery: now.rules.recovery,
            tool_hash: now.hash.clone(),
            ..operation.clone()
        })
    }

    /// Makes these calls side by side. `None` when one that changes something did not answer in time.
    pub(crate) async fn call(
        &self,
        operations: &[Operation],
        limit: Duration,
    ) -> Option<Vec<Answered>> {
        join_all(operations.iter().map(|o| self.one(o, limit)))
            .await
            .into_iter()
            .collect()
    }

    async fn one(&self, operation: &Operation, limit: Duration) -> Option<Answered> {
        let ToolCall {
            name, arguments, ..
        } = &operation.call;
        let Some(ready) = self.ready.get(name) else {
            return Some(failed(operation, format!("there is no tool named {name}")));
        };
        match timeout(limit, ready.tool.call(&operation.id, arguments.clone())).await {
            Ok(Ok(answer)) => Some(answered(operation, answer)),
            Ok(Err(ToolError::Failed(why))) => Some(failed(operation, why)),
            Ok(Err(ToolError::NoAnswer)) | Err(_) if operation.recovery == Recovery::Retry => {
                Some(failed(operation, "the tool did not answer in time".into()))
            }
            Ok(Err(ToolError::NoAnswer)) | Err(_) => None,
        }
    }

    pub(crate) async fn check(&self, operation: &Operation, limit: Duration) -> Checked {
        let Some(ready) = self.ready.get(&operation.call.name) else {
            return Checked::Unknown;
        };
        match timeout(limit, ready.tool.outcome(&operation.id)).await {
            Ok(Ok(Outcome::Happened(answer))) => Checked::Happened(answered(operation, answer)),
            Ok(Ok(Outcome::DidNotHappen)) => Checked::DidNot,
            Ok(Ok(Outcome::Unknown) | Err(_)) | Err(_) => Checked::Unknown,
        }
    }
}

/// Asks a person whether to run a call again that may have happened.
pub(crate) fn doubt(operation: Operation) -> Step {
    Step::Ask(Operation {
        standing: Standing::Unsure,
        ..operation
    })
}

/// Answers a call that will not be made.
pub(crate) fn tell(operation: &Operation, told: Told) -> Step {
    let why = match told {
        Told::Refused => "A person decided that this must not run.",
        Told::NotRepeated => {
            "It is not known whether this happened, and a person decided that it must not run again."
        }
        Told::MemoryGone => {
            "This did not finish, and what was in memory (variables, files that were not saved) is gone. Start again from the original files."
        }
    };
    Step::Answered(vec![failed(operation, why.into())])
}

fn answered(operation: &Operation, answer: Answer) -> Answered {
    let mut output = answer.output;
    if let Some((end, _)) = output.text.char_indices().nth(MAX_ANSWER) {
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
    }
}

fn failed(operation: &Operation, why: String) -> Answered {
    let mut answered = answered(operation, why.into());
    answered.failed = true;
    answered
}
