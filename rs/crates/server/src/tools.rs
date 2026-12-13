//! The tools an agent has. Each is made for one turn and holds what that turn may do, so a tool cannot reach what the agent was not given.

use std::sync::Arc;

use loamz_agents_integration::{ActingAs, ResultFiles};
use loamz_agents_kernel::Tool;
use loamz_agents_stores::ConnectionParts;

use crate::{
    code::{self, FileRun, Session},
    connections::TurnConnections,
    error::Result,
    files::VolumeReader,
    knowledge::{self, PageTool, SearchTool},
    state::Shared,
    web,
};

/// What of a tool's answer goes back to the model.
const MAX_ANSWER_CHARS: usize = 20_000;

/// One turn of an agent, as its tools see it.
pub(crate) struct Turn<'a> {
    pub workspace: &'a str,
    pub acting: &'a ActingAs,
    pub parts: &'a ConnectionParts, // What the agent was given of each connection
    pub collections: &'a [String],  // The knowledge it may search
    pub session: &'a Session,
    pub file_run: Option<Arc<FileRun>>,
}

/// The server's own tools that can be had here, with what they do. Those of connections have a dot in their names.
pub(crate) fn own_tools(app: &Shared) -> Vec<(&'static str, &'static str)> {
    let mut tools = vec![(knowledge::NAME, knowledge::DESCRIPTION)];
    if app.code.is_some() {
        tools.push((code::NAME, code::DESCRIPTION));
    }
    let web = web::TOOLS
        .iter()
        .filter(|(name, _)| app.web.available(name));
    tools.extend(web);
    tools
}

/// The tools an agent was given by `names`, ready for one turn.
pub(crate) async fn for_turn(
    app: &Shared,
    turn: &Turn<'_>,
    names: &[String],
) -> Result<Vec<Arc<dyn Tool>>> {
    let has = |tool: &str| names.iter().any(|name| name == tool);

    let connections = TurnConnections {
        workspace: turn.workspace,
        acting: turn.acting,
        parts: turn.parts,
        result_files: turn.file_run.clone().map(|run| run as Arc<dyn ResultFiles>),
    };
    let mut tools = app.connections.tools_for_turn(&connections, names).await?;

    if has(knowledge::NAME) {
        let search = SearchTool {
            api: app.knowledge.clone(),
            volumes: VolumeReader::for_agent(app, turn.workspace, turn.acting, turn.parts),
            workspace: turn.workspace.to_owned(),
            collections: turn.collections.to_vec(),
        };
        tools.push(Arc::new(PageTool(search.clone())));
        tools.push(Arc::new(search));
    }
    if let Some(code) = app.code.as_ref().filter(|_| has(code::NAME)) {
        tools.push(code.tool_for_run(turn.workspace, turn.session, turn.file_run.clone()));
    }
    tools.extend(app.web.for_run(names));
    Ok(tools)
}

/// The answer as the model gets it: cut, and told that it was.
pub(crate) fn clip(text: String) -> String {
    if text.chars().count() <= MAX_ANSWER_CHARS {
        return text;
    }
    let start: String = text.chars().take(MAX_ANSWER_CHARS).collect();
    format!("{start}\n[the answer was cut here: ask for less]")
}
