//! The result of a statement as a file for the agent's Python: an Arrow stream. Data is asked again and again whether it may still be seen.

use async_trait::async_trait;
use loamz_agents_integration::{GovernedFile, ResultFiles};
use loamz_agents_kernel::ToolError;
use serde_json::{Value, json};

use crate::tools::DataReader;

/// What every message of an Arrow stream starts with, and what its end looks like.
const STREAM_START: [u8; 4] = [0xff; 4];
const STREAM_END: [u8; 8] = [0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0];
const SMALLEST_STREAM: usize = 16;

pub(crate) struct QueryResult {
    reader: DataReader,
    run: String,
    size: usize,
    rows: u64,
    columns: Vec<Value>,
}

fn unreadable() -> ToolError {
    ToolError::Failed("Loamz Data returned an unreadable Arrow result".into())
}

/// Only the frame is looked at. The size and the type were checked before; what is malformed inside is refused by the reader in the sandbox.
fn check_stream(content: &[u8]) -> Result<(), ToolError> {
    let whole = content.len() >= SMALLEST_STREAM
        && content.starts_with(&STREAM_START)
        && content.ends_with(&STREAM_END);
    if whole { Ok(()) } else { Err(unreadable()) }
}

impl QueryResult {
    pub(crate) fn of(reader: DataReader, run: String, result: &Value) -> Result<Self, ToolError> {
        let export = &result["export"];
        let size = export["bytes"]
            .as_u64()
            .and_then(|bytes| usize::try_from(bytes).ok());
        Ok(Self {
            reader,
            run,
            size: size.ok_or_else(unreadable)?,
            rows: export["rows"].as_u64().ok_or_else(unreadable)?,
            columns: result["columns"].as_array().ok_or_else(unreadable)?.clone(),
        })
    }

    /// Hands the file to Python. The model is told where it is and what is in it, never the rows.
    pub(crate) async fn deliver(self, files: &dyn ResultFiles) -> Result<String, ToolError> {
        let (rows, columns) = (self.rows, self.columns.clone());
        let path = files.deliver(Box::new(self)).await?;
        let receipt = json!({"schema": columns, "rows": rows, "path": path}).to_string();
        files.charge(receipt.len()).await?;
        Ok(receipt)
    }
}

#[async_trait]
impl GovernedFile for QueryResult {
    fn extension(&self) -> &'static str {
        "arrow"
    }

    fn size(&self) -> usize {
        self.size
    }

    async fn content(&self) -> Result<Vec<u8>, ToolError> {
        let session = self.reader.session().await?;
        let data = &self.reader.data;
        let content = data.arrow_result(&session, &self.run, self.size).await?;
        check_stream(&content)?;
        Ok(content)
    }

    async fn check_access(&self) -> Result<(), ToolError> {
        let session = self.reader.session().await?;
        let path = format!("/runs/{}", self.run);
        let run = self.reader.data.get(&session, &path).await;
        let allowed =
            run.is_ok_and(|run| run["result_access"] == "available" && run["state"] == "succeeded");
        if allowed {
            return Ok(());
        }
        tracing::warn!(run = %self.run, "access to a query file was denied");
        Err(ToolError::Failed(
            "the query file is no longer available".into(),
        ))
    }
}
