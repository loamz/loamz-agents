//! The import of files into a collection: every file is a task, read and indexed with the sign-in of the collection's owner.

use async_trait::async_trait;
use loamz_agents_knowledge::ReadError;
use loamz_agents_runtime::{Ended, Executor, Halt, TaskError, Work};
use loamz_agents_stores::{DbError, FileOutcome, ImportFile, ImportJob, IndexedDocument};

use super::service::index;
use crate::{
    error::{Error, Result},
    files::{Access, MAX_FILE_BYTES},
    state::Shared,
};

/// Reads the files of imports.
pub(crate) struct ImportFileExecutor(pub(crate) Shared);

/// Why a file was not read: the next one may still be, or the whole import cannot go on.
enum ImportFailure {
    ThisFile(String),
    WholeImport(String),
}

impl From<Error> for ImportFailure {
    fn from(error: Error) -> Self {
        match error {
            Error::Unauthorized => {
                Self::WholeImport("your sign-in expired; import again to continue".into())
            }
            other => Self::ThisFile(other.to_string()),
        }
    }
}

impl From<DbError> for ImportFailure {
    fn from(error: DbError) -> Self {
        Error::from(error).into()
    }
}

fn pinned_file(work: &Work) -> ImportFile {
    serde_json::from_str(&work.task.pinned).unwrap_or(ImportFile {
        path: String::new(),
        size: 0,
    })
}

impl ImportFileExecutor {
    /// One file, read and indexed. What is saved stays saved, also when the server is lost before it has counted it: then the file is
    /// found unchanged.
    async fn import_file(
        &self,
        work: &Work,
        job: &ImportJob,
        file: &ImportFile,
    ) -> std::result::Result<FileOutcome, ImportFailure> {
        let (app, owner) = (&self.0, &work.task.person);
        let api = &app.knowledge;
        if !api.reader.reads(&file.path) {
            return Err(ImportFailure::ThisFile(
                "not a kind of file that is read".into(),
            ));
        }
        if usize::try_from(file.size).map_or(true, |size| size > MAX_FILE_BYTES) {
            return Err(ImportFailure::ThisFile("too large".into()));
        }
        let who = app.sign_ins.of(owner).ok_or(Error::Unauthorized)?;
        let credential = app.platform.act_for(&who).await?;
        let access = Access {
            workspace: &work.task.workspace,
            token: credential.token(),
            catalogs: None,
        };
        let files = app.platform.files();
        let files =
            files.ok_or_else(|| ImportFailure::WholeImport("this server keeps no files".into()))?;
        let bytes = files
            .read(&access, &job.volume, &file.path, MAX_FILE_BYTES)
            .await?;
        let read = match api.reader.read(&file.path, bytes).await {
            Ok(read) => read,
            Err(ReadError::Unreadable(why) | ReadError::Unavailable(why)) => {
                return Err(ImportFailure::ThisFile(why));
            }
        };
        let unread = read.unread_pages;
        let known = api
            .store
            .indexed_hash(
                &job.collection,
                &job.volume,
                &file.path,
                api.embedder.model(),
            )
            .await?;
        if known.is_some_and(|hash| hash == IndexedDocument::hash(&read.text)) {
            return Ok(FileOutcome::Unchanged { unread });
        }
        let embedder = api.embedder.as_ref();
        let document = index(embedder, &file.path, &read.text, &job.volume, &file.path).await?;
        api.store
            .replace_documents(
                &work.task.workspace,
                owner,
                &job.collection,
                std::slice::from_ref(&document),
            )
            .await?
            .ok_or_else(|| ImportFailure::WholeImport("the collection is gone".into()))?;
        Ok(FileOutcome::Indexed { unread })
    }

    async fn job(&self, work: &Work) -> Result<Option<ImportJob>> {
        Ok(self.0.knowledge.imports.job(&work.task.subject).await?)
    }
}

fn store_error(error: Error) -> TaskError {
    TaskError::Store(Box::new(error))
}

#[async_trait]
impl Executor for ImportFileExecutor {
    async fn run(&self, work: &Work) -> std::result::Result<Ended, TaskError> {
        let (imports, file) = (&self.0.knowledge.imports, pinned_file(work));
        // Its collection was deleted, or the import came to an end without this file.
        let job = self.job(work).await.map_err(store_error)?;
        let Some(job) = job.filter(|job| job.state == "running") else {
            return self.give_up(work, "the import is over").await;
        };
        let outcome = tokio::select! {
            biased;
            why = work.cut() => return if why == Halt::Lost {
                Err(TaskError::Lost)
            } else {
                self.give_up(work, "it was stopped").await
            },
            () = tokio::time::sleep_until(work.deadline()) => Err(ImportFailure::ThisFile("it took longer than its time limit".into())),
            outcome = self.import_file(work, &job, &file) => outcome,
        };
        let outcome = outcome.unwrap_or_else(|stop| match stop {
            ImportFailure::ThisFile(why) => FileOutcome::LeftOut(why),
            ImportFailure::WholeImport(why) => FileOutcome::ImportAborted(why),
        });
        imports
            .finish_file(&work.task.owned, &job.id, &file.path, &outcome)
            .await?;
        Ok(Ended::Closed)
    }

    async fn give_up(&self, work: &Work, why: &str) -> std::result::Result<Ended, TaskError> {
        let outcome = FileOutcome::LeftOut(why.to_owned());
        let imports = &self.0.knowledge.imports;
        imports
            .finish_file(
                &work.task.owned,
                &work.task.subject,
                &pinned_file(work).path,
                &outcome,
            )
            .await?;
        Ok(Ended::Closed)
    }
}
