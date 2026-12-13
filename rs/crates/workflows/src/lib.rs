//! What a workflow is: steps that need other steps, run in an order the needs allow. This crate checks a definition (the graph is the
//! `petgraph` library's), says what may run next given what has finished, and fills a step's text from the input and from the answers of
//! the steps before it (the template language is `minijinja`). It knows no database and runs nothing.

use std::collections::{BTreeMap, HashMap, HashSet};

use petgraph::{algo::toposort, graph::DiGraph};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

/// A step in the API document is one of the kinds, each a flat object that also has `id` and `needs`: written out, because deriving
/// it from the flattened pair gives an `allOf` over a `oneOf` that client generators cannot read. The wire form is the same.
impl utoipa::PartialSchema for Step {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        use utoipa::openapi::{
            ObjectBuilder, OneOfBuilder, RefOr, Type,
            schema::{ArrayBuilder, Schema, SchemaType},
        };
        let text = || ObjectBuilder::new().schema_type(SchemaType::new(Type::String));
        let variant = |kind: &str, description: &str, fields: &[&str]| {
            let mut object = ObjectBuilder::new()
                .schema_type(SchemaType::new(Type::Object))
                .description(Some(description))
                .property(
                    "id",
                    text().description(Some(
                        "Letters, digits, `_` and `-`; unique in the workflow.",
                    )),
                )
                .required("id")
                .property(
                    "needs",
                    ArrayBuilder::new()
                        .items(text())
                        .description(Some("The ids of the steps that must have succeeded first.")),
                )
                .property("kind", text().enum_values(Some([kind])))
                .required("kind");
            for field in fields {
                object = object.property(*field, text()).required(*field);
            }
            RefOr::T(Schema::Object(object.build()))
        };
        RefOr::T(Schema::OneOf(
            OneOfBuilder::new()
                .item(variant(
                    "agent",
                    "An agent answers the prompt. The prompt may use `{{ input.x }}` and `{{ steps.<id>.output }}`.",
                    &["agent_id", "prompt"],
                ))
                .item(variant(
                    "approval",
                    "A person decides before anything after it runs. The message may use what a prompt may.",
                    &["message"],
                ))
                .build(),
        ))
    }
}

impl utoipa::ToSchema for Step {}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct Invalid(pub String);

fn environment() -> minijinja::Environment<'static> {
    let mut env = minijinja::Environment::new();
    env.set_undefined_behavior(minijinja::UndefinedBehavior::Strict);
    env
}

/// Whether `definition` can be run: some steps, not too many, valid unique ids, needs that exist, no cycle, prompts that parse.
pub fn validate(definition: &Definition) -> Result<(), Invalid> {
    let steps = &definition.steps;
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(Invalid(format!("a workflow has 1 to {MAX_STEPS} steps")));
    }
    let mut seen = HashSet::new();
    for s in steps {
        let ok = !s.id.is_empty()
            && s.id.len() <= 64
            && s.id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !ok {
            return Err(Invalid(format!(
                "step id {:?} is not letters, digits, _ and -",
                s.id
            )));
        }
        if !seen.insert(s.id.as_str()) {
            return Err(Invalid(format!("step id {} is used twice", s.id)));
        }
    }
    let mut graph = DiGraph::<&str, ()>::new();
    let nodes: HashMap<&str, _> = steps
        .iter()
        .map(|s| (s.id.as_str(), graph.add_node(s.id.as_str())))
        .collect();
    for s in steps {
        for need in &s.needs {
            let from = nodes.get(need.as_str()).ok_or_else(|| {
                Invalid(format!("step {} needs {need}, which is not a step", s.id))
            })?;
            if need == &s.id {
                return Err(Invalid(format!("step {} needs itself", s.id)));
            }
            graph.add_edge(*from, nodes[s.id.as_str()], ());
        }
    }
    if let Err(cycle) = toposort(&graph, None) {
        return Err(Invalid(format!(
            "the steps need each other in a circle (at {})",
            graph[cycle.node_id()]
        )));
    }
    let env = environment();
    for s in steps {
        if let Err(e) = env.template_from_str(s.kind.text()) {
            return Err(Invalid(format!(
                "the text of step {} is not a valid template: {}",
                s.id,
                e.kind()
            )));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Running,
    AwaitingApproval,
    Succeeded,
    Failed,
    /// Not run, because a step it needs failed, was skipped or was refused.
    Skipped,
}

impl State {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "awaiting_approval" => Self::AwaitingApproval,
            "succeeded" => Self::Succeeded,
            "failed" => Self::Failed,
            "skipped" => Self::Skipped,
            _ => return None,
        })
    }

    #[must_use]
    pub fn is_over(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Skipped)
    }
}

/// How far each step has got, by id.
pub type States = HashMap<String, State>;

/// The steps that may start now: pending, with every need succeeded.
#[must_use]
pub fn ready<'a>(definition: &'a Definition, states: &States) -> Vec<&'a Step> {
    definition
        .steps
        .iter()
        .filter(|s| {
            states.get(&s.id) == Some(&State::Pending)
                && s.needs
                    .iter()
                    .all(|n| states.get(n) == Some(&State::Succeeded))
        })
        .collect()
}

/// The pending steps that can never run, because a step they need ended without succeeding. Skipping one can block others, so this
/// repeats until nothing more is blocked.
#[must_use]
pub fn blocked(definition: &Definition, states: &States) -> Vec<String> {
    let mut known = states.clone();
    let mut out = Vec::new();
    loop {
        let more: Vec<&Step> = definition
            .steps
            .iter()
            .filter(|s| {
                known.get(&s.id) == Some(&State::Pending)
                    && s.needs
                        .iter()
                        .any(|n| matches!(known.get(n), Some(State::Failed | State::Skipped)))
            })
            .collect();
        if more.is_empty() {
            return out;
        }
        for s in more {
            known.insert(s.id.clone(), State::Skipped);
            out.push(s.id.clone());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    Failed,
}

/// How the whole run ended, once every step is over; `None` while something can still happen.
#[must_use]
pub fn outcome(definition: &Definition, states: &States) -> Option<Outcome> {
    if !definition
        .steps
        .iter()
        .all(|s| states.get(&s.id).is_some_and(|st| st.is_over()))
    {
        return None;
    }
    let failed = definition
        .steps
        .iter()
        .any(|s| states.get(&s.id) == Some(&State::Failed));
    let skipped = definition
        .steps
        .iter()
        .any(|s| states.get(&s.id) == Some(&State::Skipped));
    Some(if failed || skipped {
        Outcome::Failed
    } else {
        Outcome::Succeeded
    })
}

/// Every step that has to be over before this one, however far back. Only their answers are sure to be there, so only those may be used.
#[must_use]
pub fn upstream_steps<'a>(definition: &'a Definition, step: &'a Step) -> HashSet<&'a str> {
    let mut found = HashSet::new();
    let mut look: Vec<&str> = step.needs.iter().map(String::as_str).collect();
    while let Some(id) = look.pop() {
        if found.insert(id)
            && let Some(step) = definition.steps.iter().find(|s| s.id == id)
        {
            look.extend(step.needs.iter().map(String::as_str));
        }
    }
    found
}

/// A step's text with `{{ input.x }}` and `{{ steps.<id>.output }}` filled in. A name that is not there is an error, not an empty space.
pub fn render(
    template: &str,
    input: &Value,
    outputs: &BTreeMap<String, String>,
) -> Result<String, Invalid> {
    let steps: BTreeMap<&String, Value> = outputs
        .iter()
        .map(|(k, v)| (k, json!({"output": v})))
        .collect();
    environment()
        .render_str(
            template,
            minijinja::context! { input => input, steps => steps },
        )
        .map_err(|e| Invalid(format!("its text could not be filled in: {}", e.kind())))
}
