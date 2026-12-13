//! Query execution and delivery. Both inline and file results count against the turn budget.

use super::{DataReader, QUERY, clip, text_argument};
use crate::{client::Session, query_result::QueryResult};
use async_trait::async_trait;
use loamz_agents_integration::ResultFiles;
use loamz_agents_kernel::{Answer, Rules, Tool, ToolError, ToolSpec};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const DEFAULT_ROWS: u64 = 50;
const MAX_ROWS: u64 = 200;
/// How long Data holds the answer back for a statement that is nearly done.
const ANSWER_WAIT_SECONDS: u64 = 30;
const POLL_EVERY: Duration = Duration::from_millis(700);
const GIVE_UP_AFTER: Duration = Duration::from_secs(45);

pub(super) struct Query(pub(super) DataReader);

pub(super) fn query_spec(name: String, python_can_open_files: bool) -> ToolSpec {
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

    async fn poll_run(&self, session: &Session, id: &str) -> Result<Value, ToolError> {
        let path = format!("/runs/{id}");
        let started = Instant::now();
        loop {
            tokio::time::sleep(POLL_EVERY).await;
            let run = self.0.data.get(session, &path).await?;
            if !matches!(run["state"].as_str(), Some("queued" | "running")) {
                return Ok(run);
            }
            if started.elapsed() > GIVE_UP_AFTER {
                return Err(ToolError::Failed(
                    "the statement is still running; try a smaller one".into(),
                ));
            }
        }
    }

    /// Runs the statement and waits until it has ended well.
    async fn finished_run(&self, session: &Session, statement: &Value) -> Result<Value, ToolError> {
        let data = &self.0.data;
        let (status, mut run) = data.post(session, "/sql/statements", statement).await?;

        if status == StatusCode::ACCEPTED {
            run = self.poll_run(session, &run_id(&run)?).await?;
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
