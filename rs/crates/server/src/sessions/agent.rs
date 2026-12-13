//! Makes an agent ready for a turn: its version, instructions, tools and files. In a conversation it has the rights its person has now; in
//! a step of a workflow those that an admin gave the workflow.

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_integration::ActingAs;
use loamz_agents_kernel::{Agent, AgentLoop, Entry, Prepare, Session, Tool, WakeMe, WriteNotes};
use loamz_agents_runtime::{Ended, Executor, Task, TaskError, Work};
use loamz_agents_stores::{AlwaysOn, OWNER_PREFIX};

use super::{ask_agent::ask_agent_tool, attach, view_file::ViewFile};
use crate::{
    auth::Caller,
    code,
    error::{Error, Result},
    member::Member,
    prepare::{AgentSpec, Prepared, Scope, prepare},
    state::Shared,
};

/// Runs the turns of agents.
pub(crate) struct AgentTurnExecutor {
    agents: AgentLoop,
    app: Shared,
}

impl AgentTurnExecutor {
    pub(crate) fn new(app: &Shared) -> Self {
        let agents = AgentLoop {
            store: Arc::new(app.sessions.clone()),
            prepare: Arc::new(AgentPreparer(app.clone())),
            lives: app.lives.clone(),
        };
        Self {
            agents,
            app: app.clone(),
        }
    }
}

#[async_trait]
impl Executor for AgentTurnExecutor {
    async fn run(&self, work: &Work) -> std::result::Result<Ended, TaskError> {
        let ended = self.agents.run(work).await;
        // Nobody goes on in the interpreter of a step or of a deployment's customer, so it does not stay open until it is given up.
        let alone = work.task.person.is_empty() || work.task.person.starts_with(OWNER_PREFIX);
        if let (true, Some(code)) = (alone, &self.app.code) {
            code.close(&code::Session::Step(work.task.subject.clone()))
                .await;
        }
        ended
    }

    async fn give_up(&self, work: &Work, why: &str) -> std::result::Result<Ended, TaskError> {
        self.agents.give_up(work, why).await
    }
}

/// The version of an agent that a person talks to: what is published, or for its maker also what is not published yet.
async fn available_version(
    app: &Shared,
    workspace: &str,
    person: &str,
    agent: &str,
) -> Result<i64> {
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

/// The version a conversation runs: the one it tries out, else what [`available_version`] gives.
async fn conversation_version(
    app: &Shared,
    workspace: &str,
    person: &str,
    agent: &str,
    testing: i64,
) -> Result<i64> {
    if testing == 0 {
        return available_version(app, workspace, person, agent).await;
    }
    let agent = app
        .agents
        .get(workspace, agent)
        .await?
        .ok_or_else(|| Error::Conflict("the agent of this conversation was deleted".into()))?;
    if may_try(app, &agent, person, testing).await? {
        Ok(testing)
    } else {
        Err(Error::Conflict(format!(
            "version {testing} of this agent is not published any more"
        )))
    }
}

/// Whether a person may try out a version: its maker any version of the agent, anyone else only the published one.
pub(super) async fn may_try(
    app: &Shared,
    agent: &loamz_agents_stores::Agent,
    person: &str,
    version: i64,
) -> Result<bool> {
    if agent.owner == person {
        Ok(app.agents.version(&agent.id, version).await?.is_some())
    } else {
        Ok(agent.published_version > 0 && version == agent.published_version)
    }
}

/// Whether the person can talk to this agent now, in the version the conversation tries out (0: what is published).
pub(super) async fn check(app: &Shared, m: &Member, agent: &str, testing: i64) -> Result<()> {
    if !agent.is_empty() {
        conversation_version(app, &m.ws, &m.caller.subject, agent, testing).await?;
    }
    Ok(())
}

/// Makes the agents ready: for a person who is there, for a step of a workflow, or for an always-on agent.
struct AgentPreparer(Shared);

impl AgentPreparer {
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
        let chosen =
            conversation_version(app, workspace, person, &session.agent, session.version).await?;
        let version = session.pinned.parse().unwrap_or(chosen);
        let spec = app.agents.version(&session.agent, version).await?;
        Ok((
            version.to_string(),
            AgentSpec::of(spec.ok_or(Error::Internal)?),
        ))
    }

    /// The agent of a workflow's step. In a version that an admin approved, it is the agent version pinned then, with its tools. Otherwise it
    /// is the version the agent has now (published, else the newest) and has no tools.
    async fn for_step(&self, task: &Task, session: &Session) -> Result<Agent> {
        let (app, workspace) = (&self.0, &task.workspace);
        let run = app.workflows.run_of_session(&session.id).await?;
        let run = run.ok_or_else(|| Error::Conflict("nobody asked this agent to work".into()))?;
        let agent = app.agents.get(workspace, &session.agent).await?;
        let agent = agent.ok_or_else(|| {
            Error::Conflict("the agent of this step does not exist any more".into())
        })?;
        let pins = app
            .tool_approvals
            .approval(&run.workflow_id, run.version)
            .await?;
        let pin = pins.and_then(|pins| pins.get(&agent.id).copied());
        let newest = if agent.published_version > 0 {
            agent.published_version
        } else {
            agent.latest_version
        };
        let version = pin.or(session.pinned.parse().ok()).unwrap_or(newest);
        let spec = app.agents.version(&agent.id, version).await?;
        let spec = spec.ok_or_else(|| Error::Conflict("the agent has no version".into()))?;
        let interpreter = code::Session::Step(session.id.clone());
        let scope = Scope {
            workspace,
            acting: pin.is_some().then_some(ActingAs::Service),
            session: &interpreter,
            file_run: None,
        };
        let Prepared {
            instructions,
            mut tools,
        } = prepare(app, AgentSpec::of(spec), &scope).await?;
        tools.extend(ask_agent_tool(app, workspace, &session.id, &session.owner).await?);
        Ok(Agent {
            version: version.to_string(),
            instructions: instructions.unwrap_or_default(),
            model: app.model.clone(),
            tools,
            identity: format!("workflow/{}", run.workflow_id),
            ask_first: false,
            limits: app.turns,
        })
    }

    /// An always-on agent. In the version an admin approved it has its tools; otherwise it is the version its owner may use, and it has only
    /// the tools for its own session and for asking other agents.
    async fn for_always_on(
        &self,
        task: &Task,
        session: &Session,
        settings: &AlwaysOn,
    ) -> Result<Agent> {
        let (app, workspace) = (&self.0, &task.workspace);
        let approved = settings.approved_version > 0;
        let version = if approved {
            settings.approved_version
        } else {
            available_version(app, workspace, &settings.owner, &session.agent).await?
        };
        let spec = app.agents.version(&session.agent, version).await?;
        let spec =
            spec.ok_or_else(|| Error::Conflict("the agent has no such version any more".into()))?;

        let interpreter = code::Session::Step(session.id.clone());
        let scope = Scope {
            workspace,
            acting: approved.then_some(ActingAs::Service),
            session: &interpreter,
            file_run: None,
        };
        let Prepared {
            instructions,
            mut tools,
        } = prepare(app, AgentSpec::of(spec), &scope).await?;
        let own_session_tools: [Arc<dyn Tool>; 2] = [Arc::new(WakeMe), Arc::new(WriteNotes)];
        tools.extend(own_session_tools);
        tools.extend(ask_agent_tool(app, workspace, &session.id, &settings.owner).await?);

        Ok(Agent {
            version: version.to_string(),
            instructions: instructions.unwrap_or_default(),
            model: app.model.clone(),
            tools,
            identity: format!("always-on/{}", session.id),
            ask_first: false,
            limits: app.turns,
        })
    }

    async fn for_person(&self, task: &Task, session: &Session) -> Result<Agent> {
        let (app, workspace, person) = (&self.0, &task.workspace, &task.person);
        let who = self.signed_in(workspace, person).await?;
        let (version, spec) = self.spec(workspace, person, session).await?;
        let interpreter = code::Session::Conversation(session.id.clone());
        let runs_python = spec.tools.iter().any(|name| name == code::NAME);
        let scope = Scope {
            workspace,
            acting: Some(ActingAs::from(&who)),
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
        if app.files.is_some() && (runs_python || app.sessions.has_files(&session.id).await?) {
            tools.push(Arc::new(ViewFile {
                app: app.clone(),
                workspace: workspace.clone(),
                session: session.id.clone(),
            }));
        }
        tools.extend(ask_agent_tool(app, workspace, &session.id, person).await?);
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
        match app.workspaces.standing(workspace, &who.subject).await? {
            Some(_) => Ok(who),
            None => Err(Error::Conflict(
                "you do not belong to this workspace any more".into(),
            )),
        }
    }
}

#[async_trait]
impl Prepare for AgentPreparer {
    async fn prepare(&self, task: &Task, session: &Session) -> std::result::Result<Agent, String> {
        // A deployment's customer is named by the owner of their conversation; no person signs in under such a name.
        let customer = session
            .owner
            .strip_prefix(OWNER_PREFIX)
            .and_then(|rest| rest.split_once('/'));
        let ready = if let Some((deployment, user)) = customer {
            crate::deployments::agent::prepare_for(&self.0, deployment, user, session).await
        } else if task.person.is_empty() {
            match self
                .0
                .sessions
                .always_on_agent(&task.workspace, &session.id)
                .await
            {
                Ok(Some(settings)) => self.for_always_on(task, session, &settings).await,
                Ok(None) => self.for_step(task, session).await,
                Err(error) => Err(error.into()),
            }
        } else {
            self.for_person(task, session).await
        };
        ready.map_err(|e| e.to_string())
    }

    async fn attach(&self, task: &Task, entries: &mut [Entry]) -> std::result::Result<(), String> {
        attach::show(&self.0, &task.workspace, &task.subject, entries)
            .await
            .map_err(|e| e.to_string())
    }
}
