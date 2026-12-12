//! The tools an agent has. Each is built for one run and holds that run's credential and catalogs, so a tool cannot reach what the
//! agent was not given.

use std::sync::Arc;

use loamz_agents_kernel::Tool;

use crate::platform::Scope;

/// The names an agent can be given.
pub const NAMES: [&str; 7] = [
    "list_tables",
    "describe_table",
    "query",
    "search_knowledge",
    crate::code::NAME,
    "web_fetch",
    "web_search",
];

/// Up to this many characters of a tool's answer go back to the model.
const MAX_ANSWER: usize = 20_000;

pub(crate) fn clip(text: String) -> String {
    if text.chars().count() <= MAX_ANSWER {
        return text;
    }
    let cut: String = text.chars().take(MAX_ANSWER).collect();
    format!("{cut}\n[the answer was cut here: ask for fewer rows or columns]")
}

/// Every tool an agent is given for one run, of every kind: the platform's, the knowledge search, code, MCP and the web. `credential`
/// is the only authority they carry.
pub(crate) async fn assemble(
    app: &crate::state::Shared,
    scope: &Scope<'_>,
    names: &[String],
    knowledge: &[String],
    session: &crate::code::Session,
) -> crate::error::Result<Vec<Arc<dyn Tool>>> {
    let workspace = scope.workspace;
    let mut tools = app.platform.tools(scope, names);
    if names.iter().any(|t| t == "search_knowledge") {
        let search = crate::knowledge::SearchTool {
            api: app.knowledge.clone(),
            files: app.platform.files(),
            token: scope.credential.token().to_owned(),
            workspace: workspace.to_owned(),
            catalogs: scope.catalogs.to_vec(),
            collections: knowledge.to_vec(),
        };
        tools.push(Arc::new(crate::knowledge::PageTool(search.clone())));
        tools.push(Arc::new(search));
    }
    if let Some(code) = &app.code
        && names.iter().any(|t| t == crate::code::NAME)
    {
        tools.push(code.tool_for_run(workspace, session, scope.file_run.clone()));
    }
    if names
        .iter()
        .any(|name| crate::mcp::qualified_name(name).is_some())
    {
        tools.extend(app.mcp.for_run(workspace, names).await?);
    }
    tools.extend(app.web.for_run(names));
    Ok(tools)
}
