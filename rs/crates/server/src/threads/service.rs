//! What a thread talks to: the agent it runs as, or the plain assistant. Knows nothing of HTTP.

//! Conversations: make a thread, read it, and send a message (the answer streams back as server-sent events).

use loamz_agents_stores::{RunAgent, Thread};

use crate::{
    error::{Error, Result},
    member::Member,
    prepare::AgentSpec,
    state::Shared,
};

/// What the thread's agent says, and the version it runs as. The plain assistant has no version and nothing of its own to say.
pub(crate) struct Setup {
    pub(super) agent: RunAgent,
    pub(super) spec: AgentSpec,
}

pub(crate) async fn setup(app: &Shared, m: &Member, thread: &Thread) -> Result<Setup> {
    if thread.agent_id.is_empty() {
        // The plain assistant has what the person switched on in the marketplace.
        let on = crate::marketplace::switched_on(app, m).await?;
        return Ok(Setup {
            agent: RunAgent::default(),
            spec: AgentSpec {
                instructions: on.instructions,
                tools: on.tool_names,
                switched_skills: on.skill_tool,
                ..AgentSpec::default()
            },
        });
    }
    let agent = app
        .agents
        .get(&m.ws, &thread.agent_id)
        .await?
        .ok_or_else(|| Error::Conflict("the agent of this conversation was deleted".into()))?;
    // The workspace talks to what is published; its maker also to a version not yet published.
    let version = if agent.published_version > 0 {
        agent.published_version
    } else if agent.owner == m.caller.subject {
        agent.latest_version
    } else {
        return Err(Error::Conflict(
            "the agent of this conversation is not published".into(),
        ));
    };
    let v = app
        .agents
        .version(&agent.id, version)
        .await?
        .ok_or(Error::Internal)?;
    Ok(Setup {
        agent: RunAgent {
            id: agent.id,
            version,
        },
        spec: AgentSpec::of(v),
    })
}
