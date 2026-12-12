//! One private workspace and cumulative result budget per conversation run.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

use arrow_ipc::reader::StreamReader;
use loamz_agents_kernel::ToolError;
use loamz_sandbox::{CodeRunner, Error, ExecRequest, ExecResult, Mount, OpenSession};
use serde_json::{Value, json};
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

use crate::platform::data::Data;

pub(crate) const ARROW_STREAM: &str = "application/vnd.apache.arrow.stream";
pub(crate) const BUDGET: usize = 8 << 20;
const FOLDER: &str = "query-files";

pub(crate) struct QueryFiles {
    root: PathBuf,
    _lock: File,
}

impl QueryFiles {
    pub(crate) async fn open(shared: &Path, runner: &dyn CodeRunner) -> io::Result<Self> {
        let root = shared.join(FOLDER);
        match fs::DirBuilder::new().mode(0o700).create(&root) {
            Ok(()) => {}
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    && root.symlink_metadata()?.is_dir() => {}
            Err(e) => return Err(e),
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(root.join(".lock"))?;
        lock.try_lock().map_err(io::Error::from)?;
        for entry in root.read_dir()? {
            let entry = entry?;
            if let Some(id) = entry.file_name().to_str()
                && id.parse::<Uuid>().is_ok()
                && entry.file_type()?.is_dir()
            {
                close(runner, id).await.map_err(io::Error::other)?;
                fs::remove_dir_all(entry.path())?;
            } else if entry.path().extension().is_some_and(|ext| ext == "pending") {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(Self { root, _lock: lock })
    }

    pub(crate) fn run(&self) -> Arc<FileRun> {
        Arc::new(FileRun {
            id: Uuid::new_v4().to_string(),
            root: self.root.clone(),
            state: Mutex::new(Delivery::default()),
        })
    }
}

pub(crate) struct FileRun {
    id: String,
    root: PathBuf,
    state: Mutex<Delivery>,
}

pub(crate) struct Source {
    pub data: Arc<Data>,
    pub token: String,
    pub catalogs: Vec<String>,
    pub path: String,
}

impl Source {
    async fn check(&self) -> Result<(), ToolError> {
        let view = self.data.get(&self.token, &self.path, &self.catalogs).await;
        if view
            .is_ok_and(|view| view["result_access"] == "available" && view["state"] == "succeeded")
        {
            return Ok(());
        }
        tracing::warn!(query = %self.path, "query file access was denied");
        Err(ToolError("the query file is no longer available".into()))
    }
}

#[derive(Default)]
pub(crate) struct Delivery {
    used: usize,
    sources: Vec<Source>,
    created: bool,
    denied: bool,
}

impl Delivery {
    pub(crate) fn has_files(&self) -> bool {
        self.denied || !self.sources.is_empty()
    }

    pub(crate) fn charge(&mut self, bytes: usize) -> Result<(), ToolError> {
        if bytes > BUDGET - self.used {
            return Err(ToolError("the run's query result byte budget is exhausted. Request fewer rows or columns, or aggregate in SQL.".into()));
        }
        self.used += bytes;
        Ok(())
    }

    async fn check(&self) -> Result<(), ToolError> {
        if self.denied {
            return Err(ToolError("the query file is no longer available".into()));
        }
        for source in &self.sources {
            source.check().await?;
        }
        Ok(())
    }
}

impl FileRun {
    pub(crate) async fn lock(&self) -> MutexGuard<'_, Delivery> {
        self.state.lock().await
    }

    pub(crate) async fn deliver(
        &self,
        state: &mut Delivery,
        source: Source,
        result: &Value,
    ) -> Result<String, ToolError> {
        state.check().await?;
        let size = result["export"]["bytes"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(unreadable)?;
        let rows = result["export"]["rows"].as_u64().ok_or_else(unreadable)?;
        let schema = result["columns"].as_array().ok_or_else(unreadable)?;
        let name = format!("{}.arrow", Uuid::new_v4());
        let receipt = json!({"schema": schema, "rows": rows, "path": format!("/workspace/{name}")})
            .to_string();
        // Charge the whole reservation even after a failed or partial transfer.
        state.charge(size.checked_add(receipt.len()).ok_or_else(unreadable)?)?;
        let bytes = source
            .data
            .arrow(&source.token, &source.path, &source.catalogs, size)
            .await
            .map_err(|e| ToolError(e.to_string()))?;
        validate(&bytes, schema)?;
        source.check().await?;
        let folder = self.root.join(&self.id);
        if !state.created {
            fs::DirBuilder::new()
                .mode(0o755)
                .create(&folder)
                .map_err(|e| file_error(&e))?;
            state.created = true;
        }
        self.publish(&folder, &name, &bytes)
            .map_err(|e| file_error(&e))?;
        tracing::info!(query = %source.path, run = %self.id, size, "delivered governed query file");
        state.sources.push(source);
        Ok(receipt)
    }

    fn publish(&self, folder: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
        let staging = self.root.join(format!("{}.pending", self.id));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o444)
            .open(&staging)?;
        let result = file
            .write_all(bytes)
            .and_then(|()| fs::rename(&staging, folder.join(name)));
        if result.is_err() {
            let _ = fs::remove_file(staging);
        }
        result
    }

    pub(super) async fn python(
        &self,
        state: &mut Delivery,
        runner: &dyn CodeRunner,
        request: ExecRequest,
    ) -> Result<ExecResult, ToolError> {
        self.check_python(state, runner).await?;
        runner
            .open(OpenSession {
                id: self.id.clone(),
                mounts: vec![Mount {
                    target: "/workspace".into(),
                    source: format!("{FOLDER}/{}", self.id),
                    read_only: true,
                }],
            })
            .await
            .map_err(super::failure)?;
        let mut result = runner.exec(&self.id, request).await;
        self.check_python(state, runner).await?;
        if let Ok(output) = &mut result {
            // These are private inputs, not downloadable conversation attachments.
            output.files.clear();
        }
        result.map_err(super::failure)
    }

    async fn check_python(
        &self,
        state: &mut Delivery,
        runner: &dyn CodeRunner,
    ) -> Result<(), ToolError> {
        if let Err(e) = state.check().await {
            state.denied = true;
            self.cleanup(state, runner).await;
            return Err(e);
        }
        Ok(())
    }

    pub(super) async fn finish(&self, runner: &dyn CodeRunner) {
        self.cleanup(&mut *self.lock().await, runner).await;
    }

    async fn cleanup(&self, state: &mut Delivery, runner: &dyn CodeRunner) {
        if state.created {
            if let Err(error) = close(runner, &self.id).await {
                tracing::error!(%error, run = %self.id, "could not stop the query interpreter");
                return;
            }
            if let Err(error) = fs::remove_dir_all(self.root.join(&self.id)) {
                tracing::error!(%error, run = %self.id, "could not delete query files");
            } else {
                state.created = false;
            }
        }
    }
}

async fn close(runner: &dyn CodeRunner, id: &str) -> Result<(), Error> {
    match runner.close(id).await {
        Err(Error::NotFound) => Ok(()),
        result => result,
    }
}

fn unreadable() -> ToolError {
    ToolError("Data returned an unreadable Arrow result".into())
}

fn file_error(error: &io::Error) -> ToolError {
    tracing::warn!(%error, "could not save query file");
    ToolError("the query file could not be saved".into())
}

fn validate(bytes: &[u8], columns: &[Value]) -> Result<(), ToolError> {
    // Check the Arrow stream framing and schema without decoding the record batches on the host.
    let stream = StreamReader::try_new(bytes, None).map_err(|_| unreadable())?;
    let schema = stream.schema();
    let names = schema
        .fields()
        .iter()
        .map(|field| Some(field.name().as_str()));
    if !names.eq(columns.iter().map(|col| col["name"].as_str()))
        || !bytes.ends_with(&[255, 255, 255, 255, 0, 0, 0, 0])
    {
        return Err(unreadable());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
