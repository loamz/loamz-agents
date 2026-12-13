//! A deployment's agent, made ready for one turn of a customer's conversation: the version an admin approved, and of it only what the
//! admin named. Its tools ask the customer before they do anything, unless they only read or an admin let them run without asking.

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_integration::ActingAs;
use loamz_agents_kernel::{
    Agent, Answer, Approval, Outcome, Rules, Session, Tool, ToolError, ToolSpec,
};
use loamz_agents_stores::{Access, AgentVersion};
use serde_json::Value;

use crate::{
    code,
    error::{Error, Result},
    prepare::{AgentSpec, Prepared, Scope, prepare},
    state::Shared,
};

/// The tools that only read, and so run without asking the customer. Any other tool asks, also one that says it never needs to: a
/// tool is let through here on purpose, never by default.
const ONLY_READ: [&str; 9] = [
    crate::knowledge::NAME,
    "view_page",
    code::NAME,
    "web_fetch",
    "web_search",
    "read_skill",
    "loamz-data.query",
    "loamz-data.list_tables",
    "loamz-data.describe_table",
];

/// Whether a tool runs in a deployment without asking the customer first, when no admin said otherwise.
#[must_use]
pub(crate) fn runs_without_asking(name: &str) -> bool {
    ONLY_READ.contains(&name)
}

/// The agent of a customer's conversation with deployment `id`. The deployment is read again for every turn, so switching it off, a
/// new version or a narrower access counts from the next turn on; a turn under way is stopped when it is switched off.
pub(crate) async fn prepare_for(
    app: &Shared,
    id: &str,
    user: &str,
    session: &Session,
) -> Result<Agent> {
    let deployment = app.deployments.find(id).await?;
    let deployment = deployment
        .ok_or_else(|| Error::Conflict("this deployment does not exist any more".into()))?;
    let (Some(access), true) = (&deployment.access, deployment.on) else {
        return Err(Error::Conflict("this deployment is switched off".into()));
    };
    let version = session.pinned.parse().unwrap_or(access.version);
    let found = app.agents.version(&deployment.agent, version).await?;
    let found =
        found.ok_or_else(|| Error::Conflict("the agent has no such version any more".into()))?;
    let interpreter = code::Session::Step(session.id.clone());
    let scope = Scope {
        workspace: &deployment.workspace,
        acting: Some(ActingAs::Customer {
            user: user.to_owned(),
        }),
        session: &interpreter,
        file_run: None,
    };
    let Prepared {
        instructions,
        tools,
    } = prepare(app, narrowed(found, access), &scope).await?;
    let tools = tools.into_iter().map(|tool| asking(tool, access)).collect();
    Ok(Agent {
        version: version.to_string(),
        instructions: instructions.unwrap_or_default(),
        model: app.model.clone(),
        tools,
        identity: format!("deployment/{id}"),
        ask_first: true,
        limits: app.turns,
    })
}

/// The version, with only what the access names.
fn narrowed(version: AgentVersion, access: &Access) -> AgentSpec {
    let named = |list: Vec<String>, allowed: &[String]| -> Vec<String> {
        list.into_iter()
            .filter(|name| allowed.contains(name))
            .collect()
    };
    let mut spec = AgentSpec::of(version);
    spec.tools = named(spec.tools, &access.tools);
    spec.knowledge = named(spec.knowledge, &access.knowledge);
    spec.skills
        .retain(|skill| access.skills.contains(&skill.name));
    spec.connections = spec
        .connections
        .into_iter()
        .filter_map(|(connection, parts)| {
            let allowed = access.connections.get(&connection)?;
            Some((connection, named(parts, allowed)))
        })
        .collect();
    spec
}

/// The tool, asking the customer first unless it only reads or an admin let it run without asking.
fn asking(tool: Arc<dyn Tool>, access: &Access) -> Arc<dyn Tool> {
    let name = tool.spec().name;
    let rules = tool.rules();
    let approval = if access.no_ask.contains(&name) {
        Approval::Never
    } else if rules.approval == Approval::Never && runs_without_asking(&name) {
        return tool;
    } else {
        Approval::Always
    };
    Arc::new(Asking {
        inner: tool,
        rules: Rules { approval, ..rules },
    })
}

struct Asking {
    inner: Arc<dyn Tool>,
    rules: Rules,
}

#[async_trait]
impl Tool for Asking {
    fn spec(&self) -> ToolSpec {
        self.inner.spec()
    }

    fn rules(&self) -> Rules {
        self.rules
    }

    async fn call(
        &self,
        operation: &str,
        arguments: Value,
    ) -> std::result::Result<Answer, ToolError> {
        self.inner.call(operation, arguments).await
    }

    async fn outcome(&self, operation: &str) -> std::result::Result<Outcome, ToolError> {
        self.inner.outcome(operation).await
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    struct Fixed(&'static str, Approval);

    #[async_trait]
    impl Tool for Fixed {
        fn spec(&self) -> ToolSpec {
            ToolSpec {
                name: self.0.into(),
                description: String::new(),
                parameters: Value::Null,
            }
        }

        fn rules(&self) -> Rules {
            Rules {
                approval: self.1,
                ..Rules::READ
            }
        }

        async fn call(&self, _: &str, _: Value) -> std::result::Result<Answer, ToolError> {
            Ok("done".to_owned().into())
        }
    }

    fn approval(name: &'static str, own: Approval, access: &Access) -> Approval {
        asking(Arc::new(Fixed(name, own)), access).rules().approval
    }

    #[test]
    fn only_the_named_readers_and_what_an_admin_lets_through_run_without_asking() {
        let access = Access {
            no_ask: vec!["mcp.shop.orders".into()],
            ..Access::default()
        };
        assert_eq!(
            approval("search_knowledge", Approval::Never, &access),
            Approval::Never
        );
        assert_eq!(
            approval("loamz-data.query", Approval::Never, &access),
            Approval::Never
        );
        // A tool that says it never asks, and is not one of the readers, asks all the same.
        assert_eq!(
            approval("send_mail", Approval::Never, &access),
            Approval::Always
        );
        assert_eq!(
            approval("mcp.shop.refund", Approval::ByPolicy, &access),
            Approval::Always
        );
        assert_eq!(
            approval("mcp.shop.orders", Approval::ByPolicy, &access),
            Approval::Never
        );
        // A reader that asks of its own accord keeps asking.
        assert_eq!(
            approval("web_fetch", Approval::Always, &access),
            Approval::Always
        );
    }

    #[test]
    fn the_readers_are_chosen_on_purpose() {
        assert_eq!(
            ONLY_READ,
            [
                "search_knowledge",
                "view_page",
                "run_python",
                "web_fetch",
                "web_search",
                "read_skill",
                "loamz-data.query",
                "loamz-data.list_tables",
                "loamz-data.describe_table"
            ]
        );
    }
}
