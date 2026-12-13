//! Decide which steps can run and propagate failed dependencies in definition order.

use super::{Definition, Step};
use std::collections::HashMap;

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
        .filter(|step| {
            states.get(&step.id) == Some(&State::Pending)
                && step
                    .needs
                    .iter()
                    .all(|dependency| states.get(dependency) == Some(&State::Succeeded))
        })
        .collect()
}

/// The pending steps that can never run, because a step they need ended without succeeding. Skipping one can block others, so this
/// repeats until nothing more is blocked.
#[must_use]
pub fn blocked(definition: &Definition, states: &States) -> Vec<String> {
    let mut effective_states = states.clone();
    let mut blocked_steps = Vec::new();
    loop {
        let newly_blocked: Vec<&Step> = definition
            .steps
            .iter()
            .filter(|step| {
                effective_states.get(&step.id) == Some(&State::Pending)
                    && step.needs.iter().any(|dependency| {
                        matches!(
                            effective_states.get(dependency),
                            Some(State::Failed | State::Skipped)
                        )
                    })
            })
            .collect();
        if newly_blocked.is_empty() {
            return blocked_steps;
        }
        for step in newly_blocked {
            effective_states.insert(step.id.clone(), State::Skipped);
            blocked_steps.push(step.id.clone());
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
        .all(|step| states.get(&step.id).is_some_and(|state| state.is_over()))
    {
        return None;
    }
    let failed = definition
        .steps
        .iter()
        .any(|step| states.get(&step.id) == Some(&State::Failed));
    let skipped = definition
        .steps
        .iter()
        .any(|step| states.get(&step.id) == Some(&State::Skipped));
    Some(if failed || skipped {
        Outcome::Failed
    } else {
        Outcome::Succeeded
    })
}
