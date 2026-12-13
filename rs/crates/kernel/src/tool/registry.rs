//! Bind calls to the tools and user identity authorized for this turn.

use std::{collections::HashMap, sync::Arc};

use sha2::{Digest as _, Sha256};

use super::{Approval, Rules, Tool, ToolSpec};
use crate::{Operation, Standing, ToolCall, context::text_tokens};

struct RegisteredTool {
    tool: Arc<dyn Tool>,
    rules: Rules,
    fingerprint: String,
}

pub(crate) struct ToolRegistry {
    by_name: HashMap<String, RegisteredTool>,
    pub(crate) specs: Vec<ToolSpec>,
    pub(crate) schema_tokens: usize,
}

impl ToolRegistry {
    pub(crate) fn new(tools: &[Arc<dyn Tool>], identity: &str) -> Self {
        let mut by_name = HashMap::with_capacity(tools.len());
        let mut specs = Vec::with_capacity(tools.len());
        let mut schema_tokens = 0;

        for tool in tools {
            let spec = tool.spec();
            let rules = tool.rules();
            let parameters = spec.parameters.to_string();
            let registration = RegisteredTool {
                fingerprint: approval_fingerprint(&spec, &parameters, rules, identity),
                tool: Arc::clone(tool),
                rules,
            };
            // Publish each name once. A later registration replaces the handler.
            if by_name.insert(spec.name.clone(), registration).is_none() {
                schema_tokens += text_tokens(&spec.description) + text_tokens(&parameters);
                specs.push(spec);
            }
        }
        Self {
            by_name,
            specs,
            schema_tokens,
        }
    }

    pub(super) fn lookup(&self, name: &str) -> Option<&dyn Tool> {
        self.by_name
            .get(name)
            .map(|registration| registration.tool.as_ref())
    }

    pub(crate) fn plan_call(&self, call: ToolCall, ask_first: bool) -> Operation {
        let registration = self.by_name.get(&call.name);
        // Unknown tools can only produce an error, so no approval is needed.
        let rules = registration.map_or(Rules::READ, |tool| tool.rules);
        let needs_approval = match rules.approval {
            Approval::Never => false,
            Approval::Always => true,
            Approval::ByPolicy => ask_first,
        };
        Operation {
            id: uuid::Uuid::new_v4().to_string(),
            call,
            standing: if needs_approval {
                Standing::Approval
            } else {
                Standing::Asked
            },
            recovery: rules.recovery,
            tool_hash: registration
                .map(|tool| tool.fingerprint.clone())
                .unwrap_or_default(),
            tries: 0,
        }
    }

    /// Checks again just before dispatch, including after recovery or a long wait.
    pub(crate) fn renew_approval_if_changed(&self, operation: &Operation) -> Option<Operation> {
        let current = self.by_name.get(&operation.call.name)?;
        if current.fingerprint == operation.tool_hash || current.rules == Rules::READ {
            return None;
        }
        Some(Operation {
            standing: Standing::Approval,
            recovery: current.rules.recovery,
            tool_hash: current.fingerprint.clone(),
            ..operation.clone()
        })
    }
}

/// Keep the byte encoding stable across upgrades. Existing approvals store this digest.
fn approval_fingerprint(spec: &ToolSpec, parameters: &str, rules: Rules, identity: &str) -> String {
    let mut hash = Sha256::new();
    for part in [
        spec.name.as_str(),
        &spec.description,
        parameters,
        rules.recovery.as_str(),
        &format!("{:?}", rules.approval),
        identity,
    ] {
        hash.update(part.len().to_le_bytes());
        hash.update(part.as_bytes());
    }
    format!("{:x}", hash.finalize())
}
