//! The tools that read Loamz Data. Each opens the connection again for every call, so a right that was taken away counts at once.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use loamz_agents_integration::{ResultFiles, TurnConnection};
use loamz_agents_kernel::{Answer, Rules, Tool, ToolError, ToolSpec};
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::{
    client::{Data, Session},
    query_result::QueryResult,
};

const LIST_TABLES: &str = "list_tables";
const DESCRIBE_TABLE: &str = "describe_table";
const QUERY: &str = "query";

const DEFAULT_ROWS: u64 = 50;
const MAX_ROWS: u64 = 200;
/// How long Data holds the answer back for a statement that is nearly done.
const ANSWER_WAIT_SECONDS: u64 = 30;
const POLL_EVERY: Duration = Duration::from_millis(700);
const GIVE_UP_AFTER: Duration = Duration::from_secs(45);

/// What of an answer goes back to the model.
const MAX_ANSWER_CHARS: usize = 20_000;

/// What every tool here needs: Data, and the connection as this turn uses it.
#[derive(Clone)]
pub(crate) struct DataReader {
    pub data: Arc<Data>,
    pub connection: TurnConnection,
}

impl DataReader {
    pub(crate) async fn session(&self) -> Result<Session, ToolError> {
        let connection = &self.connection;
        let catalogs = Some(connection.parts.as_slice());
        let session = self
            .data
            .session(connection.link.as_ref(), &connection.acting, catalogs);
        Ok(session.await?)
    }

    fn name_of(&self, tool: &str) -> String {
        self.connection.link.tool_name(tool)
    }
}

pub(crate) fn offers() -> Vec<ToolSpec> {
    vec![
        list_tables_spec(LIST_TABLES.into()),
        describe_table_spec(DESCRIBE_TABLE.into()),
        query_spec(QUERY.into(), false),
    ]
}

pub(crate) fn build(
    data: &Arc<Data>,
    connection: &TurnConnection,
    names: &[&str],
) -> Vec<Arc<dyn Tool>> {
    let reader = || DataReader {
        data: data.clone(),
        connection: connection.clone(),
    };
    let tool = |name: &&str| -> Option<Arc<dyn Tool>> {
        Some(match *name {
            LIST_TABLES => Arc::new(ListTables(reader())),
            DESCRIBE_TABLE => Arc::new(DescribeTable(reader())),
            QUERY => Arc::new(Query(reader())),
            _ => return None,
        })
    };
    names.iter().filter_map(tool).collect()
}

/// The answer as the model gets it: cut, and told that it was.
fn clip(text: String) -> String {
    if text.chars().count() <= MAX_ANSWER_CHARS {
        return text;
    }
    let start: String = text.chars().take(MAX_ANSWER_CHARS).collect();
    format!("{start}\n[the answer was cut here: ask for fewer rows or columns]")
}

fn text_argument<'a>(arguments: &'a Value, name: &str, hint: &str) -> Result<&'a str, ToolError> {
    arguments[name]
        .as_str()
        .ok_or_else(|| ToolError::Failed(format!("{name} is needed: {hint}")))
}

// ---------------------------------------------------------------- list_tables

struct ListTables(DataReader);

fn list_tables_spec(name: String) -> ToolSpec {
    ToolSpec {
        name,
        description: "Lists the tables you may read, as catalog.schema.table.".into(),
        parameters: json!({"type": "object", "properties": {}}),
    }
}

/// One entry of Data's tree: a catalog, a schema or a table.
struct Securable {
    id: String,
    name: String,
    kind: String,
}

async fn children(
    data: &Data,
    session: &Session,
    parent: Option<&str>,
) -> Result<Vec<Securable>, ToolError> {
    let path = match parent {
        Some(id) => format!("/securables?parent_id={id}"),
        None => "/securables".to_owned(),
    };
    let found = data.get(session, &path).await?;
    let items = found["items"].as_array().into_iter().flatten();
    Ok(items
        .filter_map(|item| {
            Some(Securable {
                id: item["id"].as_str()?.to_owned(),
                name: item["name"].as_str()?.to_owned(),
                kind: item["kind"].as_str().unwrap_or_default().to_owned(),
            })
        })
        .collect())
}

#[async_trait]
impl Tool for ListTables {
    fn spec(&self) -> ToolSpec {
        list_tables_spec(self.0.name_of(LIST_TABLES))
    }

    fn rules(&self) -> Rules {
        Rules::READ
    }

    async fn call(&self, _operation: &str, _arguments: Value) -> Result<Answer, ToolError> {
        let (data, session) = (self.0.data.as_ref(), self.0.session().await?);
        let mut tables = Vec::new();
        for catalog in children(data, &session, None).await? {
            let schemas = children(data, &session, Some(&catalog.id)).await?;
            for schema in schemas.iter().filter(|entry| entry.kind == "schema") {
                let entries = children(data, &session, Some(&schema.id)).await?;
                let names = entries
                    .iter()
                    .filter(|entry| entry.kind == "table")
                    .map(|table| format!("{}.{}.{}", catalog.name, schema.name, table.name));
                tables.extend(names);
            }
        }
        tables.sort();
        Ok(clip(json!({"tables": tables}).to_string()).into())
    }
}

// ---------------------------------------------------------------- describe_table

struct DescribeTable(DataReader);

fn describe_table_spec(name: String) -> ToolSpec {
    ToolSpec {
        name,
        description: "The columns (name and type) of a table you may read.".into(),
        parameters: json!({
            "type": "object",
            "properties": {"table": {"type": "string", "description": "catalog.schema.table"}},
            "required": ["table"]
        }),
    }
}

/// The id of `catalog.schema.table`. A table that does not exist and one that may not be read are the same answer.
async fn table_id(data: &Data, session: &Session, full_name: &str) -> Result<String, ToolError> {
    let parts: Vec<&str> = full_name.split('.').collect();
    if parts.len() != 3 {
        return Err(ToolError::Failed(
            "name a table as catalog.schema.table".into(),
        ));
    }

    let mut parent: Option<String> = None;
    for part in parts {
        let entries = children(data, session, parent.as_deref()).await?;
        parent = entries
            .into_iter()
            .find(|entry| entry.name == part)
            .map(|entry| entry.id);
        if parent.is_none() {
            break;
        }
    }
    parent.ok_or_else(|| {
        ToolError::Failed(format!("{full_name} was not found, or you may not read it"))
    })
}

#[async_trait]
impl Tool for DescribeTable {
    fn spec(&self) -> ToolSpec {
        describe_table_spec(self.0.name_of(DESCRIBE_TABLE))
    }

    fn rules(&self) -> Rules {
        Rules::READ
    }

    async fn call(&self, _operation: &str, arguments: Value) -> Result<Answer, ToolError> {
        let table = text_argument(&arguments, "table", "catalog.schema.table")?;
        let (data, session) = (self.0.data.as_ref(), self.0.session().await?);
        let id = table_id(data, &session, table).await?;
        let found = data.get(&session, &format!("/tables/{id}")).await?;
        Ok(clip(json!({"table": table, "columns": found["columns"]}).to_string()).into())
    }
}

// ---------------------------------------------------------------- query

struct Query(DataReader);

fn query_spec(name: String, python_can_open_files: bool) -> ToolSpec {
    let outputs = if python_can_open_files {
        json!(["inline", "file"])
    } else {
        json!(["inline"])
    };
    ToolSpec {
        name,
        description: "Runs one SQL SELECT over tables you may read (name each as catalog.schema.table) and returns its rows.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "sql": {"type": "string", "description": "One SELECT statement."},
                "output": {"type": "string", "enum": outputs},
                "limit": {"type": "integer", "description": format!("Rows to return, at most {MAX_ROWS} (default {DEFAULT_ROWS}).")}
            },
            "required": ["sql"]
        }),
    }
}

impl Query {
    /// Where the result goes when the model asked for a file; `None` when it asked for rows.
    fn file_output(&self, arguments: &Value) -> Result<Option<&Arc<dyn ResultFiles>>, ToolError> {
        let refused = || ToolError::Failed("file output requires a shared Python workspace".into());
        match arguments["output"].as_str() {
            None | Some("inline") => Ok(None),
            Some("file") => {
                let files = self.0.connection.result_files.as_ref();
                files.map(Some).ok_or_else(refused)
            }
            Some(_) => Err(refused()),
        }
    }

    /// Runs the statement and waits until it has ended well.
    async fn finished_run(&self, session: &Session, statement: &Value) -> Result<Value, ToolError> {
        let data = &self.0.data;
        let (status, mut run) = data.post(session, "/sql/statements", statement).await?;

        if status == StatusCode::ACCEPTED {
            let path = format!("/runs/{}", run_id(&run)?);
            let started = Instant::now();
            loop {
                tokio::time::sleep(POLL_EVERY).await;
                run = data.get(session, &path).await?;
                if !matches!(run["state"].as_str(), Some("queued" | "running")) {
                    break;
                }
                if started.elapsed() > GIVE_UP_AFTER {
                    return Err(ToolError::Failed(
                        "the statement is still running; try a smaller one".into(),
                    ));
                }
            }
        }

        match (run["state"].as_str(), run["error"].as_str()) {
            (Some("succeeded"), _) => Ok(run),
            (_, Some(error)) => Err(ToolError::Failed(error.to_owned())),
            (state, None) => Err(ToolError::Failed(format!(
                "the statement {}",
                state.unwrap_or("failed")
            ))),
        }
    }
}

/// The id goes into addresses, so it has to be what Data's ids are.
fn run_id(run: &Value) -> Result<String, ToolError> {
    run["id"]
        .as_str()
        .filter(|id| id.parse::<uuid::Uuid>().is_ok())
        .map(str::to_owned)
        .ok_or_else(|| ToolError::Failed("Loamz Data did not return a valid run ID".into()))
}

#[async_trait]
impl Tool for Query {
    fn spec(&self) -> ToolSpec {
        let python_can_open_files = self.0.connection.result_files.is_some();
        query_spec(self.0.name_of(QUERY), python_can_open_files)
    }

    fn rules(&self) -> Rules {
        Rules::READ
    }

    async fn call(&self, _operation: &str, arguments: Value) -> Result<Answer, ToolError> {
        let sql = text_argument(&arguments, "sql", "one SELECT statement")?;
        let limit = arguments["limit"].as_u64().unwrap_or(DEFAULT_ROWS);
        let output_file = self.file_output(&arguments)?;

        let statement = json!({
            "sql": sql,
            "limit": limit.clamp(1, MAX_ROWS),
            "wait_s": ANSWER_WAIT_SECONDS,
            "export": output_file.is_some(),
        });
        let session = self.0.session().await?;
        let run = self.finished_run(&session, &statement).await?;
        let result = &run["result"];

        if let Some(files) = output_file {
            let file = QueryResult::of(self.0.clone(), run_id(&run)?, result)?;
            return file.deliver(files.as_ref()).await.map(Into::into);
        }

        let rows = json!({
            "columns": result["columns"],
            "rows": result["rows"],
            "truncated": result["truncated"],
        });
        let answer = clip(rows.to_string());
        if let Some(files) = &self.0.connection.result_files {
            files.charge(answer.len()).await?;
        }
        Ok(answer.into())
    }
}
