//! Makes an agent ready for a turn: what its version says, and as whom it acts, becomes the instructions the model is given and the
//! tools it may call. A conversation, a workflow's step and an always-on agent are made ready here, and nowhere else.

use std::sync::Arc;

use loamz_agents_integration::ActingAs;
use loamz_agents_kernel::Tool;
use loamz_agents_stores::{AgentVersion, ConnectionParts, SkillRef};

use crate::{
    code::{FileRun, Session},
    error::Result,
    state::Shared,
    tools::{self, Turn},
};

/// What an agent says it is.
#[derive(Default)]
pub(crate) struct AgentSpec {
    pub instructions: Option<String>, // None for the plain assistant
    pub tools: Vec<String>,
    pub connections: ConnectionParts, // What it may use of each connection
    pub knowledge: Vec<String>,
    pub skills: Vec<SkillRef>,
    pub switched_skills: Option<Arc<dyn Tool>>, // Loads what the person switched on in the marketplace: the plain assistant only
}

impl AgentSpec {
    pub fn of(version: AgentVersion) -> Self {
        Self {
            instructions: Some(version.instructions),
            tools: version.tools,
            connections: version.connections,
            knowledge: version.knowledge,
            skills: version.skills,
            switched_skills: None,
        }
    }
}

/// Where a turn happens, and as whom.
pub(crate) struct Scope<'a> {
    pub workspace: &'a str,
    pub acting: Option<ActingAs>, // None for an agent that works by itself in a version no admin approved: it has no tools and no skills
    pub session: &'a Session,
    pub file_run: Option<Arc<FileRun>>,
}

pub(crate) struct Prepared {
    pub instructions: Option<String>,
    pub tools: Vec<Arc<dyn Tool>>,
}

pub(crate) async fn prepare(app: &Shared, spec: AgentSpec, scope: &Scope<'_>) -> Result<Prepared> {
    let mut instructions = spec.instructions;
    let Some(acting) = &scope.acting else {
        return Ok(Prepared {
            instructions,
            tools: Vec::new(),
        });
    };

    let turn = Turn {
        workspace: scope.workspace,
        acting,
        parts: &spec.connections,
        collections: &spec.knowledge,
        session: scope.session,
        file_run: scope.file_run.clone(),
    };
    let mut tools = tools::for_turn(app, &turn, &spec.tools).await?;
    tools.extend(spec.switched_skills);

    if let Some(text) = &mut instructions {
        let skills = crate::skills::for_run(&app.skills, scope.workspace, &spec.skills, text);
        tools.extend(skills.await?);
    }
    Ok(Prepared {
        instructions,
        tools,
    })
}
