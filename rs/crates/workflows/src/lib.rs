//! What a workflow is: steps that need other steps, run in an order the needs allow. This crate checks a definition (the graph is the
//! `petgraph` library's), says what may run next given what has finished, and fills a step's text from the input and from the answers of
//! the steps before it (the template language is `minijinja`). It knows no database and runs nothing.

mod progress;
mod schema;
mod validate;

pub use progress::{Outcome, State, States, blocked, outcome, ready};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
pub use validate::validate;

pub const MAX_STEPS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = WorkflowDefinition)]
pub struct Definition {
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Letters, digits, `_` and `-`; unique in the workflow.
    pub id: String,
    /// The ids of the steps that must have succeeded first.
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    /// An agent answers the prompt. The prompt may use `{{ input.x }}` and `{{ steps.<id>.output }}`.
    Agent { agent_id: String, prompt: String },
    /// A person decides before anything after it runs. The message may use what a prompt may.
    Approval { message: String },
}

impl Kind {
    /// What the agent is told, or the person is asked.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Agent { prompt, .. } => prompt,
            Self::Approval { message } => message,
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct Invalid(pub String);

fn environment() -> minijinja::Environment<'static> {
    let mut env = minijinja::Environment::new();
    env.set_undefined_behavior(minijinja::UndefinedBehavior::Strict);
    env
}

/// Every step that has to be over before this one, however far back. Only their answers are sure to be there, so only those may be used.
#[must_use]
pub fn upstream_steps<'a>(definition: &'a Definition, step: &'a Step) -> HashSet<&'a str> {
    let mut upstream = HashSet::new();
    let mut pending: Vec<&str> = step.needs.iter().map(String::as_str).collect();
    while let Some(id) = pending.pop() {
        if upstream.insert(id)
            && let Some(step) = definition.steps.iter().find(|candidate| candidate.id == id)
        {
            pending.extend(step.needs.iter().map(String::as_str));
        }
    }
    upstream
}

/// A step's text with `{{ input.x }}` and `{{ steps.<id>.output }}` filled in. A name that is not there is an error, not an empty space.
pub fn render(
    template: &str,
    input: &Value,
    outputs: &BTreeMap<String, String>,
) -> Result<String, Invalid> {
    let steps: BTreeMap<&String, Value> = outputs
        .iter()
        .map(|(step_id, output)| (step_id, json!({"output": output})))
        .collect();
    environment()
        .render_str(
            template,
            minijinja::context! { input => input, steps => steps },
        )
        .map_err(|e| Invalid(format!("its text could not be filled in: {}", e.kind())))
}
