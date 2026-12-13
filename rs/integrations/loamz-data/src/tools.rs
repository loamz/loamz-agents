//! The tools that read Loamz Data. Each opens the connection again for every call, so a right that was taken away counts at once.

mod query;
use crate::client::{Data, Session};
use async_trait::async_trait;
use loamz_agents_integration::TurnConnection;
use loamz_agents_kernel::{Answer, Rules, Tool, ToolError, ToolSpec};
use query::{Query, query_spec};
use serde_json::{Value, json};
use std::sync::Arc;

const LIST_TABLES: &str = "list_tables";
const DESCRIBE_TABLE: &str = "describe_table";
const QUERY: &str = "query";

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
