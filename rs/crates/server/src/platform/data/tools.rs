//! The tools that read Loamz Data. Each holds one run's token and catalogs, so it cannot reach what the agent was not given.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use serde_json::{Value, json};

use super::Data;
use crate::{
    code::{Delivery, FileRun, Source},
    platform::Scope,
    tools::clip,
};

/// Each tool's name and what it does, as people choosing an agent's tools read it.
pub const TOOLS: [(&str, &str); 3] = [
    ("list_tables", "Lists the tables the agent may read."),
    (
        "describe_table",
        "The columns of a table the agent may read.",
    ),
    (
        "query",
        "Runs one SQL SELECT over tables the agent may read.",
    ),
];

/// A statement that has not finished after this long is given up on.
const WAIT: Duration = Duration::from_secs(45);

/// The tools of `names` that read Data, for one run.
pub(super) fn build(data: &Arc<Data>, scope: &Scope<'_>, names: &[String]) -> Vec<Arc<dyn Tool>> {
    let base = || Base {
        data: data.clone(),
        token: scope.credential.token().to_owned(),
        workspace: scope.workspace.to_owned(),
        catalogs: scope.catalogs.to_vec(),
    };
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    for name in names {
        match name.as_str() {
            "list_tables" => tools.push(Arc::new(ListTables(base()))),
            "describe_table" => tools.push(Arc::new(DescribeTable(base()))),
            "query" => tools.push(Arc::new(Query(
                base(),
                scope.file_run.clone(),
                tokio::sync::Mutex::new(Delivery::default()),
            ))),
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
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        Ok(v["items"].as_array().cloned().unwrap_or_default())
    }

    /// The id of `catalog.schema.table`, or why it cannot be found (the same words whether it exists or not).
    async fn table_id(&self, full: &str) -> Result<String, ToolError> {
        let parts: Vec<&str> = full.split('.').collect();
        if parts.len() != 3 {
            return Err(ToolError::Failed(
                "name a table as catalog.schema.table".into(),
            ));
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
                    ToolError::Failed(format!("{full} was not found, or you may not read it"))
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

    fn rules(&self) -> loamz_agents_kernel::Rules {
        loamz_agents_kernel::Rules::READ
    }

    async fn call(&self, _: &str, _: Value) -> Result<loamz_agents_kernel::Answer, ToolError> {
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
        Ok(clip(json!({"tables": names}).to_string()).into())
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

    fn rules(&self) -> loamz_agents_kernel::Rules {
        loamz_agents_kernel::Rules::READ
    }

    async fn call(
        &self,
        _: &str,
        arguments: Value,
    ) -> Result<loamz_agents_kernel::Answer, ToolError> {
        let table = arguments["table"]
            .as_str()
            .ok_or_else(|| ToolError::Failed("table is needed: catalog.schema.table".into()))?;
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
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        Ok(clip(json!({"table": table, "columns": v["columns"]}).to_string()).into())
    }
}

struct Query(Base, Option<Arc<FileRun>>, tokio::sync::Mutex<Delivery>);

#[async_trait]
impl Tool for Query {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "query".into(),
            description: "Runs one SQL SELECT over tables you may read (name each as catalog.schema.table) and returns its rows.".into(),
            parameters: json!({"type": "object", "properties": {
                "sql": {"type": "string", "description": "One SELECT statement."},
                "output": {"type": "string", "enum": if self.1.is_some() { vec!["inline", "file"] } else { vec!["inline"] }},
                "limit": {"type": "integer", "description": "Rows to return, at most 200 (default 50)."}
            }, "required": ["sql"]}),
        }
    }

    fn rules(&self) -> loamz_agents_kernel::Rules {
        loamz_agents_kernel::Rules::READ
    }

    async fn call(
        &self,
        _: &str,
        arguments: Value,
    ) -> Result<loamz_agents_kernel::Answer, ToolError> {
        let sql = arguments["sql"]
            .as_str()
            .ok_or_else(|| ToolError::Failed("sql is needed".into()))?;
        let limit = arguments["limit"].as_u64().unwrap_or(50).clamp(1, 200);
        let file = match arguments["output"].as_str() {
            Some("file") if self.1.is_some() => true,
            Some("inline") | None => false,
            _ => {
                return Err(ToolError::Failed(
                    "file output requires a shared Python workspace".into(),
                ));
            }
        };
        let body = json!({"sql": sql, "limit": limit, "wait_s": 30, "export": file});
        let mut delivery = match &self.1 {
            Some(run) => run.lock().await,
            None => self.2.lock().await,
        };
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
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        if status == 202 {
            let id = run["id"]
                .as_str()
                .ok_or_else(|| {
                    ToolError::Failed("the data service gave no run to wait for".into())
                })?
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
                    .map_err(|e| ToolError::Failed(e.to_string()))?;
                if !matches!(run["state"].as_str(), Some("queued" | "running")) {
                    break;
                }
                if started.elapsed() > WAIT {
                    return Err(ToolError::Failed(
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
            return Err(ToolError::Failed(why));
        }
        let result = &run["result"];
        if file && let Some(files) = &self.1 {
            let id = run["id"]
                .as_str()
                .and_then(|id| id.parse::<uuid::Uuid>().ok())
                .ok_or_else(|| ToolError::Failed("Data did not return a valid run ID".into()))?;
            let source = Source {
                data: self.0.data.clone(),
                token: self.0.token.clone(),
                catalogs: self.0.catalogs.clone(),
                path: self.0.path(&format!("/runs/{id}")),
            };
            return files
                .deliver(&mut delivery, source, result)
                .await
                .map(Into::into);
        }
        let output = clip(json!({"columns": result["columns"], "rows": result["rows"], "truncated": result["truncated"]}).to_string());
        delivery.charge(output.len())?;
        Ok(output.into())
    }
}
