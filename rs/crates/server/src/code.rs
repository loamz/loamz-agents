//! The code interpreter. `run_python` runs in the sandbox service, a separate process with no model key, database or token; this
//! server only speaks the `CodeRunner` contract to it. With this server's own files, a conversation has a folder both sides see: what
//! the person uploads there is in `/workspace`, and what the code writes there can be downloaded.

mod query_files;
pub(crate) use query_files::{ARROW_STREAM, Delivery, FileRun, QueryFiles, Source};

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolError, ToolOutput, ToolSpec};
use loamz_sandbox::{CodeRunner, Error, ExecRequest, ExecResult, Mount, OpenSession};
use serde_json::{Value, json};

use crate::{platform::LocalFiles, state::Shared};

pub const NAME: &str = "run_python";
pub const DESCRIPTION: &str = "Runs Python in a private sandbox with no network.";
/// Volumes with this prefix are conversations' folders: their owner's alone.
pub const CONVERSATION_PREFIX: &str = "chat-";

const TIMEOUT_MS: u64 = 60_000;
const MAX_STDOUT: usize = 14_000;
const MAX_STDERR: usize = 4_000;
const MAX_FILES_SHOWN: usize = 50;

/// Whose interpreter a call runs in.
#[derive(Clone, Debug)]
pub enum Session {
    /// One per conversation, by its id: variables and files stay between messages.
    Conversation(String),
    /// One per workflow step, gone with it and without a folder.
    Step(String),
}

impl Session {
    fn id(&self) -> &str {
        match self {
            Self::Conversation(id) | Self::Step(id) => id,
        }
    }

    fn volume(&self) -> Option<String> {
        match self {
            Self::Conversation(id) => Some(format!("{CONVERSATION_PREFIX}{id}")),
            Self::Step(_) => None,
        }
    }
}

pub struct Code {
    runner: Arc<dyn CodeRunner>,
    files: Option<LocalFiles>,
    query_files: Option<QueryFiles>,
}

impl Code {
    #[must_use]
    pub fn new(runner: Arc<dyn CodeRunner>, files: Option<LocalFiles>) -> Self {
        Self {
            runner,
            files,
            query_files: None,
        }
    }

    pub(crate) fn with_query_files(mut self, query_files: Option<QueryFiles>) -> Self {
        self.query_files = query_files;
        self
    }

    pub(crate) fn file_run(&self) -> Option<Arc<FileRun>> {
        self.query_files.as_ref().map(QueryFiles::run)
    }

    pub(crate) async fn finish_file_run(&self, run: &FileRun) {
        run.finish(self.runner.as_ref()).await;
    }

    pub(crate) fn tool_for_run(
        self: &Arc<Self>,
        workspace: &str,
        session: &Session,
        file_run: Option<Arc<FileRun>>,
    ) -> Arc<dyn Tool> {
        Arc::new(RunPython {
            code: self.clone(),
            workspace: workspace.to_owned(),
            session: session.clone(),
            file_run,
        })
    }

    /// Ends a session; one that never started, or has expired, is already ended.
    pub async fn close(&self, session: &Session) {
        match self.runner.close(session.id()).await {
            Ok(()) | Err(Error::NotFound) => {}
            // The service closes idle sessions by itself.
            Err(error) => tracing::warn!(%error, "could not close an interpreter"),
        }
    }
}

/// Deletes what a conversation left in the interpreter and on disk.
pub(crate) async fn forget(
    app: &Shared,
    workspace: &str,
    thread: &str,
) -> crate::error::Result<()> {
    let session = Session::Conversation(thread.to_owned());
    if let Some(code) = &app.code {
        code.close(&session).await;
    }
    if let (Some(files), Some(volume)) = (app.platform.uploads(), session.volume()) {
        files.remove_volume(workspace, &volume).await?;
    }
    Ok(())
}

struct RunPython {
    code: Arc<Code>,
    workspace: String,
    session: Session,
    file_run: Option<Arc<FileRun>>,
}

fn failure(error: Error) -> ToolError {
    ToolError(match error {
        Error::Timeout => format!(
            "the code ran longer than {} seconds; the interpreter was stopped and its variables are gone",
            TIMEOUT_MS / 1000
        ),
        Error::Gone => "the interpreter stopped (out of memory, or the code ended the process); its variables are gone".into(),
        Error::TooLarge => "the code is too long".into(),
        Error::Conflict => "the interpreter is busy with another call; call again after it".into(),
        Error::AtCapacity => "every interpreter is in use; try again later".into(),
        other => {
            tracing::warn!(error = %other, "the sandbox service");
            "the code interpreter is not available".into()
        }
    })
}

impl RunPython {
    /// Opens the session, replacing one whose interpreter stopped.
    async fn open(&self) -> Result<(), ToolError> {
        let mut mounts = Vec::new();
        if let (Some(files), Some(volume)) = (&self.code.files, self.session.volume()) {
            files
                .prepare(&self.workspace, &volume)
                .await
                .map_err(|e| ToolError(e.to_string()))?;
            mounts.push(Mount {
                target: "/workspace".into(),
                source: format!("{}/{volume}", self.workspace),
                read_only: false,
            });
        }
        let request = OpenSession {
            id: self.session.id().to_owned(),
            mounts,
        };
        match self.code.runner.open(request.clone()).await {
            Err(Error::Gone) => {
                self.code.close(&self.session).await;
                self.code.runner.open(request).await
            }
            opened => opened,
        }
        .map(drop)
        .map_err(failure)
    }
}

/// The start of `text`, or for an error its end, where Python says what went wrong.
fn shorten(text: &str, limit: usize, keep_end: bool) -> (String, bool) {
    let count = text.chars().count();
    if count <= limit {
        return (text.to_owned(), false);
    }
    let skip = if keep_end { count - limit } else { 0 };
    (text.chars().skip(skip).take(limit).collect(), true)
}

fn answer(result: ExecResult) -> ToolOutput {
    let (stdout, cut_out) = shorten(&result.stdout, MAX_STDOUT, false);
    let (stderr, cut_err) = shorten(&result.stderr, MAX_STDERR, true);
    let more = result.files.len() > MAX_FILES_SHOWN;
    let files: Vec<Value> = result
        .files
        .into_iter()
        .take(MAX_FILES_SHOWN)
        .map(|f| json!({"path": f.path, "size": f.size}))
        .collect();
    json!({"ok": result.ok, "stdout": stdout, "stderr": stderr, "files": files,
        "truncated": result.truncated || cut_out || cut_err || more})
    .to_string()
    .into()
}

#[async_trait]
impl Tool for RunPython {
    fn spec(&self) -> ToolSpec {
        let folder = if self.code.files.is_some() && self.session.volume().is_some() {
            " Files in /workspace stay for this conversation and the person can download them; save results there."
        } else {
            ""
        };
        ToolSpec {
            name: NAME.into(),
            description: format!(
                "{DESCRIPTION} numpy, pandas, matplotlib and openpyxl are installed besides the standard library. Print whatever you want to see. Ordinary runs keep their conversation variables. A run that receives a query file switches to its own interpreter. Variables in that interpreter do not carry over. Read query files with pyarrow.ipc.open_stream.{folder}"
            ),
            parameters: json!({"type": "object", "properties": {"code": {"type": "string", "description": "Python to run."}}, "required": ["code"]}),
        }
    }

    fn rules(&self) -> loamz_agents_kernel::Rules {
        loamz_agents_kernel::Rules {
            recovery: loamz_agents_kernel::Recovery::Interpreter,
            approval: loamz_agents_kernel::Approval::Never,
        }
    }

    async fn call(
        &self,
        _: &str,
        arguments: Value,
    ) -> Result<loamz_agents_kernel::Answer, ToolError> {
        let code = arguments["code"]
            .as_str()
            .ok_or_else(|| ToolError("code is needed".into()))?
            .to_owned();
        let request = ExecRequest {
            code,
            timeout_ms: TIMEOUT_MS,
        };
        let mut files = match &self.file_run {
            Some(run) => Some(run.lock().await),
            None => None,
        };
        if let (Some(run), Some(files)) = (&self.file_run, &mut files)
            && files.has_files()
        {
            return run
                .python(files, self.code.runner.as_ref(), request)
                .await
                .map(|done| answer(done).into());
        }
        self.open().await?;
        self.code
            .runner
            .exec(self.session.id(), request)
            .await
            .map(|done| answer(done).into())
            .map_err(failure)
    }
}
