//! An agent asks an always-on agent something. The question is sent with the answer of the call, and the reply comes back later as a
//! message of its own, so the asking agent finishes its turn instead of waiting.

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_kernel::{
    AgentRequest, Answer, Approval, Recovery, Rules, Tool, ToolError, ToolSpec,
};
use loamz_agents_stores::{AlwaysOn, Audience, MAX_REQUEST_DEPTH};
use serde_json::{Value, json};

use crate::{error::Result, state::Shared};

const MAX_QUESTION_CHARS: usize = 4000;

/// An always-on agent that the asking session may ask: its owner owns both, or the agent listens to the whole workspace.
fn may_ask(target: &AlwaysOn, asker_owner: &str) -> bool {
    target.owner == asker_owner || target.audience == Audience::Workspace
}

pub(crate) struct AskAgent {
    app: Shared,
    workspace: String,
    asker_session: String,
    asker_owner: String,
    reachable: Vec<AlwaysOn>,
}

/// The tool, when there is any always-on agent this session may ask.
pub(crate) async fn ask_agent_tool(
    app: &Shared,
    workspace: &str,
    asker_session: &str,
    asker_owner: &str,
) -> Result<Option<Arc<dyn Tool>>> {
    let agents = app.sessions.always_on_agents(workspace).await?;
    let reachable: Vec<AlwaysOn> = agents
        .into_iter()
        .filter(|agent| agent.id != asker_session && !agent.paused && may_ask(agent, asker_owner))
        .collect();
    if reachable.is_empty() {
        return Ok(None);
    }
    Ok(Some(Arc::new(AskAgent {
        app: app.clone(),
        workspace: workspace.to_owned(),
        asker_session: asker_session.to_owned(),
        asker_owner: asker_owner.to_owned(),
        reachable,
    })))
}

impl AskAgent {
    fn failed(reason: impl Into<String>) -> ToolError {
        ToolError::Failed(reason.into())
    }
}

#[async_trait]
impl Tool for AskAgent {
    fn spec(&self) -> ToolSpec {
        let listed: Vec<String> = self
            .reachable
            .iter()
            .map(|agent| format!("- {} (agent_id {})", agent.title, agent.id))
            .collect();
        let ids: Vec<&str> = self
            .reachable
            .iter()
            .map(|agent| agent.id.as_str())
            .collect();
        ToolSpec {
            name: "ask_agent".into(),
            description: format!(
                "Asks an always-on agent something. Its answer comes back to you later as a message of its own, so finish your turn after asking. You can ask:\n{}",
                listed.join("\n")
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "agent_id": {"type": "string", "enum": ids},
                    "question": {"type": "string", "description": "Everything it needs to know to answer, at most 4000 characters."}
                },
                "required": ["agent_id", "question"],
                "additionalProperties": false
            }),
        }
    }

    fn rules(&self) -> Rules {
        // The question is sent once per call: sending it again under the same call changes nothing.
        Rules {
            recovery: Recovery::RetrySameId,
            approval: Approval::Never,
        }
    }

    async fn call(&self, _: &str, arguments: Value) -> std::result::Result<Answer, ToolError> {
        let target_id = arguments["agent_id"].as_str().unwrap_or_default();
        let question = arguments["question"].as_str().unwrap_or_default().trim();
        if question.is_empty() || question.chars().count() > MAX_QUESTION_CHARS {
            return Err(Self::failed("ask a question of 1 to 4000 characters"));
        }

        // Agents that keep asking each other would never stop by themselves.
        let depth = self.app.sessions.request_depth(&self.asker_session).await;
        let depth = depth.map_err(|e| Self::failed(e.to_string()))?;
        if depth >= MAX_REQUEST_DEPTH {
            return Err(Self::failed(
                "you are answering a question that has already gone through several agents: answer it yourself",
            ));
        }

        // Asked again, not trusted from when the turn began: the agent or who may ask it can have changed since.
        let target = self
            .app
            .sessions
            .always_on_agent(&self.workspace, target_id)
            .await;
        let target = target.map_err(|e| Self::failed(e.to_string()))?;
        let Some(target) = target.filter(|agent| may_ask(agent, &self.asker_owner)) else {
            return Err(Self::failed("there is no such agent you may ask"));
        };

        let mut answer = Answer::from(format!(
            "Asked {}. Its answer comes to you as a message of its own; finish your turn now.",
            target.title
        ));
        answer.request = Some(AgentRequest {
            session: target.id,
            text: question.to_owned(),
        });
        Ok(answer)
    }
}
