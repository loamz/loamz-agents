//! Getting a run ready, for a conversation and for a workflow step alike: what an agent version says, plus who it acts as, becomes
//! the instructions the model is given and the tools it may call. Nothing else builds either.

use std::sync::Arc;

use loamz_agents_kernel::Tool;
use loamz_agents_stores::{AgentVersion, SkillRef};

use crate::{auth::Caller, code::Session, error::Result, state::Shared};

/// What an agent says it is: its instructions, tools, catalogs, knowledge and skills.
#[derive(Default)]
pub(crate) struct AgentSpec {
    /// None for the plain assistant, which has no instructions of its own.
    pub instructions: Option<String>,
    pub tools: Vec<String>,
    pub catalogs: Vec<String>,
    pub knowledge: Vec<String>,
    pub skills: Vec<SkillRef>,
    /// The tool that loads a skill the person switched on in the marketplace (the plain assistant only).
    pub switched_skills: Option<Arc<dyn Tool>>,
}

impl AgentSpec {
    pub fn of(version: AgentVersion) -> Self {
        Self {
            instructions: Some(version.instructions),
            tools: version.tools,
            catalogs: version.catalogs,
            knowledge: version.knowledge,
            skills: version.skills,
            switched_skills: None,
        }
    }
}

/// As whom the run acts.
pub(crate) enum Acting<'a> {
    /// A person who is talking to the agent: tools read as them.
    Person(&'a Caller),
    /// A workflow step or an always-on agent: nobody is there. It reads as the workspace's workflow identity, and only in a version an
    /// admin approved (`approved`); otherwise it has neither tools nor skills.
    Service { approved: bool },
}

/// Where the run happens.
pub(crate) struct Scope<'a> {
    pub workspace: &'a str,
    pub acting: Acting<'a>,
    /// The code interpreter the run uses.
    pub session: &'a Session,
    pub file_run: Option<Arc<crate::code::FileRun>>,
}

pub(crate) struct Prepared {
    pub instructions: Option<String>,
    pub tools: Vec<Arc<dyn Tool>>,
}

pub(crate) async fn prepare(app: &Shared, spec: AgentSpec, scope: &Scope<'_>) -> Result<Prepared> {
    let AgentSpec {
        mut instructions,
        tools: names,
        catalogs,
        knowledge,
        skills,
        switched_skills,
    } = spec;
    let (credential, skills_allowed) = match scope.acting {
        Acting::Person(caller) => {
            let credential = if names.is_empty() {
                None
            } else {
                Some(app.platform.act_for(caller).await?)
            };
            (credential, true)
        }
        Acting::Service { approved } => {
            let credential = if approved && !(names.is_empty() && skills.is_empty()) {
                app.platform.act_for_workflow(scope.workspace).await?
            } else {
                None
            };
            let allowed = credential.is_some();
            (credential, allowed)
        }
    };
    let mut tools = match credential {
        Some(credential) => {
            crate::tools::assemble(
                app,
                &crate::platform::Scope {
                    workspace: scope.workspace,
                    credential: &credential,
                    catalogs: &catalogs,
                    file_run: scope.file_run.clone(),
                },
                &names,
                &knowledge,
                scope.session,
            )
            .await?
        }
        None => vec![],
    };
    tools.extend(switched_skills);
    if skills_allowed
        && let Some(text) = &mut instructions
        && let Some(tool) =
            crate::skills::for_run(&app.skills, scope.workspace, &skills, text).await?
    {
        tools.push(tool);
    }
    Ok(Prepared {
        instructions,
        tools,
    })
}
