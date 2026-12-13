//! Keep the validation order stable so a malformed definition gets the same first error.

use super::{Definition, Invalid, MAX_STEPS, Step, environment};
use petgraph::{algo::toposort, graph::DiGraph};
use std::collections::{HashMap, HashSet};

/// Whether `definition` can be run: some steps, not too many, valid unique ids, needs that exist, no cycle, prompts that parse.
pub fn validate(definition: &Definition) -> Result<(), Invalid> {
    let steps = &definition.steps;
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(Invalid(format!("a workflow has 1 to {MAX_STEPS} steps")));
    }
    validate_ids(steps)?;
    validate_dependencies(steps)?;
    validate_templates(steps)
}

fn validate_ids(steps: &[Step]) -> Result<(), Invalid> {
    let mut seen = HashSet::new();
    for step in steps {
        let valid_id = !step.id.is_empty()
            && step.id.len() <= 64
            && step
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !valid_id {
            return Err(Invalid(format!(
                "step id {:?} is not letters, digits, _ and -",
                step.id
            )));
        }
        if !seen.insert(step.id.as_str()) {
            return Err(Invalid(format!("step id {} is used twice", step.id)));
        }
    }
    Ok(())
}

fn validate_dependencies(steps: &[Step]) -> Result<(), Invalid> {
    let mut graph = DiGraph::<&str, ()>::new();
    let nodes: HashMap<&str, _> = steps
        .iter()
        .map(|step| (step.id.as_str(), graph.add_node(step.id.as_str())))
        .collect();
    for step in steps {
        for need in &step.needs {
            let from = nodes.get(need.as_str()).ok_or_else(|| {
                Invalid(format!(
                    "step {} needs {need}, which is not a step",
                    step.id
                ))
            })?;
            if need == &step.id {
                return Err(Invalid(format!("step {} needs itself", step.id)));
            }
            graph.add_edge(*from, nodes[step.id.as_str()], ());
        }
    }
    if let Err(cycle) = toposort(&graph, None) {
        return Err(Invalid(format!(
            "the steps need each other in a circle (at {})",
            graph[cycle.node_id()]
        )));
    }
    Ok(())
}

fn validate_templates(steps: &[Step]) -> Result<(), Invalid> {
    let env = environment();
    for step in steps {
        if let Err(error) = env.template_from_str(step.kind.text()) {
            return Err(Invalid(format!(
                "the text of step {} is not a valid template: {}",
                step.id,
                error.kind()
            )));
        }
    }
    Ok(())
}
