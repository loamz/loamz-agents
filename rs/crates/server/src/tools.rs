//! The tools an agent has. Each is built for one run and holds the person's exchanged token and the catalogs the agent may read, so a
//! tool cannot reach what the agent was not given.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use serde_json::{Value, json};

use crate::data::Data;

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
/// Those of them that read Loamz Data.
pub const DATA_NAMES: [&str; 3] = ["list_tables", "describe_table", "query"];

/// Up to this many characters of a tool's answer go back to the model.
const MAX_ANSWER: usize = 20_000;
/// A statement that has not finished after this long is given up on.
const WAIT: Duration = Duration::from_secs(45);

pub(crate) fn clip(text: String) -> String {
    if text.chars().count() <= MAX_ANSWER {
        return text;
    }
    let cut: String = text.chars().take(MAX_ANSWER).collect();
    format!("{cut}\n[the answer was cut here: ask for fewer rows or columns]")
}

/// What Data is called with for a person: their token exchanged. Without Data there is nothing to call and the token is empty.
pub(crate) async fn data_token(
    app: &crate::state::Shared,
    person: &str,
) -> crate::error::Result<String> {
    match &app.data {
        Some(data) => data.token_for(person).await,
        None => Ok(String::new()),
    }
}

/// Every tool an agent is given for one run, of every kind: the data tools, the knowledge search and the MCP tools. `token` is what Data
/// is called with (the person's exchanged token, or the workspace's workflow identity); it is the only authority the tools carry.
pub(crate) async fn assemble(
    app: &crate::state::Shared,
    workspace: &str,
    token: &str,
    names: &[String],
    catalogs: &[String],
    knowledge: &[String],
    session: &crate::code::Session,
) -> crate::error::Result<Vec<Arc<dyn Tool>>> {
    // The data tools exist only with Loamz Data.
    let mut tools = app.data.as_ref().map_or_else(Vec::new, |data| {
        data_tools(data, token, workspace, catalogs, names)
    });
    if names.iter().any(|t| t == "search_knowledge") {
        tools.push(Arc::new(crate::knowledge::SearchTool {
            api: app.knowledge.clone(),
            files: app.files.clone(),
            token: token.to_owned(),
            workspace: workspace.to_owned(),
            catalogs: catalogs.to_vec(),
            collections: knowledge.to_vec(),
        }));
    }
    if let Some(code) = &app.code
        && names.iter().any(|t| t == crate::code::NAME)
    {
        tools.push(code.tool(workspace, session));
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

/// The tools of `names` for a run in `workspace`.
pub fn data_tools(
    data: &Arc<Data>,
    token: &str,
    workspace: &str,
    catalogs: &[String],
    names: &[String],
) -> Vec<Arc<dyn Tool>> {
    let base = || Base {
        data: data.clone(),
        token: token.to_owned(),
        workspace: workspace.to_owned(),
        catalogs: catalogs.to_vec(),
    };
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    for name in names {
        match name.as_str() {
            "list_tables" => tools.push(Arc::new(ListTables(base()))),
            "describe_table" => tools.push(Arc::new(DescribeTable(base()))),
            "query" => tools.push(Arc::new(Query(base()))),
            _ => {}
        }
    }
    tools
}

struct Base {
    data: Arc<Data>,
    token: String,
    workspace: String,
    catalogs: Vec<String>,
}

impl Base {
    fn path(&self, rest: &str) -> String {
        format!("/api/v1/workspaces/{}{rest}", self.workspace)
    }

    async fn children(&self, parent: &str) -> Result<Vec<Value>, ToolError> {
        let suffix = if parent.is_empty() {
            String::new()
        } else {
            format!("?parent_id={parent}")
        };
        let v = self
            .data
            .get(
                &self.token,
                &self.path(&format!("/securables{suffix}")),
                &self.catalogs,
            )
            .await
            .map_err(ToolError)?;
        Ok(v["items"].as_array().cloned().unwrap_or_default())
    }

    /// The id of `catalog.schema.table`, or why it cannot be found (the same words whether it exists or not).
    async fn table_id(&self, full: &str) -> Result<String, ToolError> {
        let parts: Vec<&str> = full.split('.').collect();
        if parts.len() != 3 {
            return Err(ToolError("name a table as catalog.schema.table".into()));
        }
        let mut parent = String::new();
        for part in parts {
            let found = self
                .children(&parent)
                .await?
                .into_iter()
                .find(|c| c["name"] == part);
            parent = found
                .and_then(|c| c["id"].as_str().map(str::to_owned))
                .ok_or_else(|| {
                    ToolError(format!("{full} was not found, or you may not read it"))
                })?;
        }
        Ok(parent)
    }
}

struct ListTables(Base);

#[async_trait]
impl Tool for ListTables {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "list_tables".into(),
            description: "Lists the tables you may read, as catalog.schema.table.".into(),
            parameters: json!({"type": "object", "properties": {}}),
        }
    }

    async fn call(&self, _: Value) -> Result<String, ToolError> {
        let mut names = Vec::new();
        for catalog in self.0.children("").await? {
            let (Some(cid), Some(cname)) = (catalog["id"].as_str(), catalog["name"].as_str())
            else {
                continue;
            };
            for schema in self.0.children(cid).await? {
                let (Some(sid), Some(sname)) = (schema["id"].as_str(), schema["name"].as_str())
                else {
                    continue;
                };
                if schema["kind"] != "schema" {
                    continue;
                }
                for entry in self.0.children(sid).await? {
                    if let (true, Some(t)) = (entry["kind"] == "table", entry["name"].as_str()) {
                        names.push(format!("{cname}.{sname}.{t}"));
                    }
                }
            }
        }
        names.sort();
        Ok(clip(json!({"tables": names}).to_string()))
    }
}

struct DescribeTable(Base);

#[async_trait]
impl Tool for DescribeTable {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "describe_table".into(),
            description: "The columns (name and type) of a table you may read.".into(),
            parameters: json!({"type": "object", "properties": {"table": {"type": "string", "description": "catalog.schema.table"}}, "required": ["table"]}),
        }
    }

    async fn call(&self, arguments: Value) -> Result<String, ToolError> {
        let table = arguments["table"]
            .as_str()
            .ok_or_else(|| ToolError("table is needed: catalog.schema.table".into()))?;
        let id = self.0.table_id(table).await?;
        let v = self
            .0
            .data
            .get(
                &self.0.token,
                &self.0.path(&format!("/tables/{id}")),
                &self.0.catalogs,
            )
            .await
            .map_err(ToolError)?;
        Ok(clip(
            json!({"table": table, "columns": v["columns"]}).to_string(),
        ))
    }
}

struct Query(Base);

#[async_trait]
impl Tool for Query {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "query".into(),
            description: "Runs one SQL SELECT over tables you may read (name each as catalog.schema.table) and returns its rows.".into(),
            parameters: json!({"type": "object", "properties": {
                "sql": {"type": "string", "description": "One SELECT statement."},
                "limit": {"type": "integer", "description": "Rows to return, at most 200 (default 50)."}
            }, "required": ["sql"]}),
        }
    }

    async fn call(&self, arguments: Value) -> Result<String, ToolError> {
        let sql = arguments["sql"]
            .as_str()
            .ok_or_else(|| ToolError("sql is needed".into()))?;
        let limit = arguments["limit"].as_u64().unwrap_or(50).clamp(1, 200);
        let body = json!({"sql": sql, "limit": limit, "wait_s": 30});
        let (status, mut run) = self
            .0
            .data
            .post(
                &self.0.token,
                &self.0.path("/sql/statements"),
                &self.0.catalogs,
                &body,
            )
            .await
            .map_err(ToolError)?;
        if status == 202 {
            let id = run["id"]
                .as_str()
                .ok_or_else(|| ToolError("the data service gave no run to wait for".into()))?
                .to_owned();
            let started = std::time::Instant::now();
            loop {
                tokio::time::sleep(Duration::from_millis(700)).await;
                run = self
                    .0
                    .data
                    .get(
                        &self.0.token,
                        &self.0.path(&format!("/runs/{id}")),
                        &self.0.catalogs,
                    )
                    .await
                    .map_err(ToolError)?;
                if !matches!(run["state"].as_str(), Some("queued" | "running")) {
                    break;
                }
                if started.elapsed() > WAIT {
                    return Err(ToolError(
                        "the statement is still running; try a smaller one".into(),
                    ));
                }
            }
        }
        if run["state"] != "succeeded" {
            let why = run["error"].as_str().map_or_else(
                || {
                    format!(
                        "the statement {}",
                        run["state"].as_str().unwrap_or("failed")
                    )
                },
                str::to_owned,
            );
            return Err(ToolError(why));
        }
        let result = &run["result"];
        Ok(clip(json!({"columns": result["columns"], "rows": result["rows"], "truncated": result["truncated"]}).to_string()))
    }
}
