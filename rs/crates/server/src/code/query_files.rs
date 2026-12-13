//! Results of connections as files for the agent's Python. Each turn has a folder and an interpreter of its own for them, a bound on how
//! much it brings in, and every file is asked about again before and after Python has run: whoever lost a right sees nothing made from it.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

use async_trait::async_trait;
use loamz_agents_integration::{GovernedFile, ResultFiles};
use loamz_agents_kernel::ToolError;
use loamz_sandbox::{CodeRunner, Error, ExecRequest, ExecResult, Mount, OpenSession};
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

/// What one turn may bring in from outside, to the model and to Python together.
const BUDGET: usize = 8 << 20;
const FOLDER: &str = "query-files";
const PYTHON_FOLDER: &str = "/workspace"; // Where Python sees this turn's files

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

    pub(crate) fn run(&self, runner: Arc<dyn CodeRunner>) -> Arc<FileRun> {
        Arc::new(FileRun {
            id: Uuid::new_v4().to_string(),
            root: self.root.clone(),
            runner,
            state: Mutex::new(Delivery::default()),
        })
    }
}

/// It lives as long as the tools that use it: when the last of them is gone, so are its files and its interpreter.
pub(crate) struct FileRun {
    id: String,
    root: PathBuf,
    runner: Arc<dyn CodeRunner>,
    state: Mutex<Delivery>,
}

#[derive(Default)]
pub(crate) struct Delivery {
    used: usize,
    files: Vec<Box<dyn GovernedFile>>,
    created: bool, // There is a folder and maybe an interpreter to clean up
    denied: bool,  // A file may not be seen any more, so nothing made from it may either
}

impl Delivery {
    pub(crate) fn has_files(&self) -> bool {
        self.denied || !self.files.is_empty()
    }

    fn charge(&mut self, bytes: usize) -> Result<(), ToolError> {
        if bytes > BUDGET - self.used {
            return Err(ToolError::Failed("this turn has brought in as much as it may. Ask for fewer rows or columns, or aggregate in the query.".into()));
        }
        self.used += bytes;
        Ok(())
    }

    async fn check(&self) -> Result<(), ToolError> {
        if self.denied {
            return Err(ToolError::Failed(
                "the query file is no longer available".into(),
            ));
        }
        for file in &self.files {
            file.check_access().await?;
        }
        Ok(())
    }
}

impl FileRun {
    pub(crate) async fn lock(&self) -> MutexGuard<'_, Delivery> {
        self.state.lock().await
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
        request: ExecRequest,
    ) -> Result<ExecResult, ToolError> {
        self.check_python(state).await?;
        self.runner
            .open(OpenSession {
                id: self.id.clone(),
                mounts: vec![Mount {
                    target: PYTHON_FOLDER.into(),
                    source: format!("{FOLDER}/{}", self.id),
                    read_only: true,
                }],
            })
            .await
            .map_err(super::failure)?;
        let mut result = self.runner.exec(&self.id, request).await;
        self.check_python(state).await?;
        if let Ok(output) = &mut result {
            // These are private inputs, not downloadable conversation attachments.
            output.files.clear();
        }
        result.map_err(super::failure)
    }

    async fn check_python(&self, state: &mut Delivery) -> Result<(), ToolError> {
        if let Err(e) = state.check().await {
            state.denied = true;
            if state.created && clean(self.runner.as_ref(), &self.id, &self.root).await {
                state.created = false;
            }
            return Err(e);
        }
        Ok(())
    }
}

#[async_trait]
impl ResultFiles for FileRun {
    async fn charge(&self, bytes: usize) -> Result<(), ToolError> {
        self.lock().await.charge(bytes)
    }

    async fn deliver(&self, file: Box<dyn GovernedFile>) -> Result<String, ToolError> {
        let mut state = self.lock().await;
        state.check().await?;

        // Counted also when the transfer then fails: it was asked for.
        state.charge(file.size())?;
        let content = file.content().await?;
        if content.len() > file.size() {
            return Err(ToolError::Failed(
                "the result is larger than it said it would be".into(),
            ));
        }
        file.check_access().await?;

        let folder = self.root.join(&self.id);
        if !state.created {
            fs::DirBuilder::new()
                .mode(0o755)
                .create(&folder)
                .map_err(|e| file_error(&e))?;
            state.created = true;
        }
        let name = format!("{}.{}", Uuid::new_v4(), file.extension());
        self.publish(&folder, &name, &content)
            .map_err(|e| file_error(&e))?;
        tracing::info!(run = %self.id, size = content.len(), "delivered a governed query file");
        state.files.push(file);
        Ok(format!("{PYTHON_FOLDER}/{name}"))
    }
}

impl Drop for FileRun {
    fn drop(&mut self) {
        if !self.state.get_mut().created {
            return;
        }
        let (id, root, runner) = (self.id.clone(), self.root.clone(), self.runner.clone());
        // What is left when the server stops is deleted when it starts again.
        if let Ok(server) = tokio::runtime::Handle::try_current() {
            server.spawn(async move { clean(runner.as_ref(), &id, &root).await });
        }
    }
}

/// Stops the interpreter of a run and deletes its files, and says whether that worked.
async fn clean(runner: &dyn CodeRunner, id: &str, root: &Path) -> bool {
    if let Err(error) = close(runner, id).await {
        tracing::error!(%error, run = %id, "could not stop the query interpreter");
        return false;
    }
    if let Err(error) = fs::remove_dir_all(root.join(id)) {
        tracing::error!(%error, run = %id, "could not delete query files");
        return false;
    }
    true
}

async fn close(runner: &dyn CodeRunner, id: &str) -> Result<(), Error> {
    match runner.close(id).await {
        Err(Error::NotFound) => Ok(()),
        result => result,
    }
}

fn file_error(error: &io::Error) -> ToolError {
    tracing::warn!(%error, "could not save query file");
    ToolError::Failed("the query file could not be saved".into())
}

#[cfg(test)]
mod tests;
