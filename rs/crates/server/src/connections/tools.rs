//! The tools agents get from a workspace's connections. A tool is named after its connection: `loamz-data.query`, `mcp.github.search`.

use std::{collections::HashSet, sync::Arc};

use loamz_agents_integration::{ActingAs, ResultFiles, TurnConnection};
use loamz_agents_kernel::Tool;
use loamz_agents_stores::ConnectionParts;

use super::WorkspaceConnections;
use crate::error::Result;

/// How one turn of an agent uses the workspace's connections.
pub(crate) struct TurnConnections<'a> {
    pub workspace: &'a str,
    pub acting: &'a ActingAs,
    pub parts: &'a ConnectionParts, // What the agent was given of each connection
    pub result_files: Option<Arc<dyn ResultFiles>>,
}

/// Those of `names` that belong to a connection, without its prefix.
fn names_of<'a>(prefix: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let own_name = |name: &'a str| name.strip_prefix(prefix)?.strip_prefix('.');
    names.into_iter().filter_map(own_name).collect()
}

impl WorkspaceConnections {
    /// Every tool that the workspace's connections offer now, with what it does. A connection that does not answer is left out: its own
    /// page says what is wrong with it.
    pub(crate) async fn offered_tools(&self, workspace: &str) -> Result<Vec<(String, String)>> {
        let mut offered = Vec::new();
        for connection in self.all(workspace).await? {
            let link = connection.link.as_ref();
            if let Ok(tools) = connection.kind.offers(link).await {
                let named = tools
                    .into_iter()
                    .map(|tool| (link.tool_name(&tool.name), tool.description));
                offered.extend(named);
            }
        }
        Ok(offered)
    }

    /// The first of `names` that no connection of the workspace offers.
    pub(crate) async fn unknown_tool<'a>(
        &self,
        workspace: &str,
        names: &[&'a str],
    ) -> Result<Option<&'a str>> {
        if names.is_empty() {
            return Ok(None);
        }
        let mut offered = HashSet::new();
        for connection in self.all(workspace).await? {
            let link = connection.link.as_ref();
            if names_of(link.prefix(), names.iter().copied()).is_empty() {
                continue;
            }
            let tools = connection.kind.offers(link).await?;
            offered.extend(tools.iter().map(|tool| link.tool_name(&tool.name)));
        }
        Ok(names.iter().copied().find(|name| !offered.contains(*name)))
    }

    /// Those of `names` that the workspace's connections have, ready for one turn.
    pub(crate) async fn tools_for_turn(
        &self,
        turn: &TurnConnections<'_>,
        names: &[String],
    ) -> Result<Vec<Arc<dyn Tool>>> {
        if !names.iter().any(|name| name.contains('.')) {
            return Ok(Vec::new());
        }
        let mut tools = Vec::new();
        for connection in self.all(turn.workspace).await? {
            let wanted = names_of(connection.link.prefix(), names.iter().map(String::as_str));
            if wanted.is_empty() {
                continue;
            }
            let parts = turn.parts.get(connection.link.prefix());
            let used = TurnConnection {
                link: connection.link,
                acting: turn.acting.clone(),
                parts: parts.cloned().unwrap_or_default(),
                result_files: turn.result_files.clone(),
            };
            tools.extend(connection.kind.tools(&used, &wanted).await?);
        }
        Ok(tools)
    }
}

#[cfg(test)]
mod tests {
    use super::names_of;

    #[test]
    fn a_connection_gets_only_the_names_that_start_with_its_own() {
        let names = ["mcp.git.search", "mcp.github.search", "web_search"];
        assert_eq!(names_of("mcp.git", names), ["search"]);
        assert!(names_of("loamz-data", names).is_empty());
    }
}
