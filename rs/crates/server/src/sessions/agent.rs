//! Makes the agent of a conversation ready for a turn: its version, instructions, tools and files, with the rights its person has now.

use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use loamz_agents_kernel::{Agent, AgentLoop, Entry, Prepare, Session};
use loamz_agents_runtime::{Executor, Kind, Task};

use super::{attach, view_file::ViewFile};
use crate::{
    auth::Caller,
    code,
    error::{Error, Result},
    member::Member,
    prepare::{Acting, AgentSpec, Prepared, Scope, prepare},
    state::Shared,
};

/// Starts this server's work: from here on it takes what is due.
pub async fn start(app: &Shared) {
    let agents = AgentLoop {
        store: Arc::new(app.sessions.clone()),
        prepare: Arc::new(Chats(app.clone())),
        lives: app.lives.clone(),
    };
    let executors = HashMap::from([(Kind::Agent, Arc::new(agents) as Arc<dyn Executor>)]);
    app.runtime.start(executors).await;
}

/// The version of an agent that a person talks to: what is published, or for its maker also what is not published yet.
async fn version(app: &Shared, workspace: &str, person: &str, agent: &str) -> Result<i64> {
    let agent = app
        .agents
        .get(workspace, agent)
        .await?
        .ok_or_else(|| Error::Conflict("the agent of this conversation was deleted".into()))?;
    if agent.published_version > 0 {
        Ok(agent.published_version)
    } else if agent.owner == person {
        Ok(agent.latest_version)
    } else {
        Err(Error::Conflict(
            "the agent of this conversation is not published".into(),
        ))
    }
}

/// Whether the person can talk to this agent now.
pub(super) async fn check(app: &Shared, m: &Member, agent: &str) -> Result<()> {
    if !agent.is_empty() {
        version(app, &m.ws, &m.caller.subject, agent).await?;
    }
    Ok(())
}

struct Chats(Shared);

impl Chats {
    /// What the agent says it is, and its version. The plain assistant has no version, and what the person switched on in the marketplace.
    async fn spec(
        &self,
        workspace: &str,
        person: &str,
        session: &Session,
    ) -> Result<(String, AgentSpec)> {
        let app = &self.0;
        if session.agent.is_empty() {
            let on = crate::marketplace::switched_on(app, workspace, person).await?;
            let spec = AgentSpec {
                instructions: on.instructions,
                tools: on.tool_names,
                switched_skills: on.skill_tool,
                ..AgentSpec::default()
            };
            return Ok((String::new(), spec));
        }
        // Asked also when the version is settled: an agent that was deleted or withdrawn does not go on.
        let newest = version(app, workspace, person, &session.agent).await?;
        let version = session.pinned.parse().unwrap_or(newest);
        let spec = app.agents.version(&session.agent, version).await?;
        Ok((
            version.to_string(),
            AgentSpec::of(spec.ok_or(Error::Internal)?),
        ))
    }

    async fn ready(&self, task: &Task, session: &Session) -> Result<Agent> {
        let (app, workspace, person) = (&self.0, &task.workspace, &task.person);
        let who = self.signed_in(workspace, person).await?;
        let (version, spec) = self.spec(workspace, person, session).await?;
        let interpreter = code::Session::Conversation(session.id.clone());
        let runs_python = spec.tools.iter().any(|name| name == code::NAME);
        let scope = Scope {
            workspace,
            acting: Acting::Person(&who),
            session: &interpreter,
            file_run: match &app.code {
                Some(code) if runs_python => code.file_run(),
                _ => None,
            },
        };
        let Prepared {
            instructions,
            mut tools,
        } = prepare(app, spec, &scope).await?;
        // There is something to look at: files were sent here, or the agent's Python can save some.
        if app.platform.uploads().is_some()
            && (runs_python || app.sessions.has_files(&session.id).await?)
        {
            tools.push(Arc::new(ViewFile {
                app: app.clone(),
                workspace: workspace.clone(),
                session: session.id.clone(),
            }));
        }
        Ok(Agent {
            version,
            instructions: instructions.unwrap_or_default(),
            model: app.model.clone(),
            tools,
            identity: format!("person/{person}"),
            // The person is there and asked for it. What nobody can take back is asked about after a crash, not before.
            ask_first: false,
            limits: app.turns,
        })
    }

    /// The person's sign-in, if they are still here and still belong to the workspace.
    async fn signed_in(&self, workspace: &str, person: &str) -> Result<Caller> {
        let app = &self.0;
        let who = app.sign_ins.of(person).ok_or_else(|| {
            Error::Conflict("your sign-in ended before this was answered; say it again".into())
        })?;
        match app.platform.standing(&who, workspace).await? {
            Some(_) => Ok(who),
            None => Err(Error::Conflict(
                "you do not belong to this workspace any more".into(),
            )),
        }
    }
}

#[async_trait]
impl Prepare for Chats {
    async fn prepare(&self, task: &Task, session: &Session) -> std::result::Result<Agent, String> {
        self.ready(task, session).await.map_err(|e| e.to_string())
    }

    async fn attach(&self, task: &Task, entries: &mut [Entry]) -> std::result::Result<(), String> {
        attach::show(&self.0, &task.workspace, &task.subject, entries)
            .await
            .map_err(|e| e.to_string())
    }
}
