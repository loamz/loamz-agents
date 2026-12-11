//! The import of a volume's files into a collection, which goes on after the request that started it has been answered.

use std::{sync::Arc, time::Duration};

use loamz_agents_knowledge::ReadError;
use loamz_agents_stores::{IndexedDocument, Progress};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::service::{KnowledgeApi, MAX_NAMED, index};
use crate::{
    error::{Error, Result},
    files::{Access, FileEntry, Files, MAX_FILE_BYTES},
};

/// How often a running import says it is alive.
pub(crate) const IMPORT_BEAT: Duration = Duration::from_secs(5);

/// One import being worked on: whose it is, where its files are and what it may read them with.
pub(crate) struct Importing {
    pub(super) api: KnowledgeApi,
    pub(super) files: Arc<dyn Files>,
    pub(super) workspace: String,
    pub(super) owner: String,
    pub(super) token: String,
    pub(super) collection: String,
    pub(super) job: String,
    pub(super) volume: String,
}

/// What became of one file.
pub(crate) enum Outcome {
    Indexed(Box<IndexedDocument>, Vec<u32>),
    Unchanged(Vec<u32>),
    LeftOut(String),
}

impl Importing {
    /// One file, read and indexed. A file that cannot be read is left out and said why; a service that cannot be reached ends the
    /// import.
    async fn one(&self, file: &FileEntry) -> Result<Outcome> {
        if !self.api.reader.reads(&file.path) {
            return Ok(Outcome::LeftOut("not a kind of file that is read".into()));
        }
        if usize::try_from(file.size).map_or(true, |size| size > MAX_FILE_BYTES) {
            return Ok(Outcome::LeftOut("too large".into()));
        }
        let access = Access {
            workspace: &self.workspace,
            token: &self.token,
            catalogs: None,
        };
        let bytes = self
            .files
            .read(&access, &self.volume, &file.path, MAX_FILE_BYTES)
            .await?;
        let read = match self.api.reader.read(&file.path, bytes).await {
            Ok(read) => read,
            Err(ReadError::Unreadable(why)) => return Ok(Outcome::LeftOut(why)),
            Err(ReadError::Unavailable(why)) => return Err(Error::Unavailable(why)),
        };
        let known = self
            .api
            .store
            .indexed_hash(
                &self.collection,
                &self.volume,
                &file.path,
                self.api.embedder.model(),
            )
            .await?;
        if known.is_some_and(|hash| hash == IndexedDocument::hash(&read.text)) {
            return Ok(Outcome::Unchanged(read.unread_pages));
        }
        match index(
            self.api.embedder.as_ref(),
            &file.path,
            &read.text,
            &self.volume,
            &file.path,
        )
        .await
        {
            Ok(doc) => Ok(Outcome::Indexed(Box::new(doc), read.unread_pages)),
            Err(Error::Invalid(why)) => Ok(Outcome::LeftOut(why)),
            Err(other) => Err(other),
        }
    }

    /// Every file in turn, each saved as soon as it is read, so that what is done stays done.
    async fn all(&self, selected: Vec<FileEntry>) -> Result<()> {
        let mut report = Report::default();
        let mut at = Progress::default();
        for file in selected {
            let (unread, left_out) = match self.one(&file).await? {
                Outcome::Indexed(doc, unread) => {
                    // The collection can be deleted while it is being filled.
                    self.api
                        .store
                        .replace_documents(
                            &self.workspace,
                            &self.owner,
                            &self.collection,
                            std::slice::from_ref(&doc),
                        )
                        .await?
                        .ok_or(Error::NotFound)?;
                    at.indexed += 1;
                    (unread, None)
                }
                Outcome::Unchanged(unread) => {
                    at.unchanged += 1;
                    (unread, None)
                }
                Outcome::LeftOut(reason) => (vec![], Some(reason)),
            };
            if let Some(reason) = left_out {
                report.left_out_total += 1;
                if report.left_out.len() < MAX_NAMED {
                    report.left_out.push(LeftOut {
                        path: file.path.clone(),
                        reason,
                    });
                }
            }
            if !unread.is_empty() {
                report.incomplete_total += 1;
                if report.incomplete.len() < MAX_NAMED {
                    report.incomplete.push(Incomplete {
                        path: file.path,
                        unread_pages: unread,
                    });
                }
            }
            at.done += 1;
            let written = serde_json::to_string(&report).map_err(|_| Error::Internal)?;
            self.api.imports.progress(&self.job, at, &written).await?;
        }
        Ok(())
    }

    /// Runs the job to its end, saying all along that it is alive, also while it waits its turn.
    pub(super) async fn run(self, selected: Vec<FileEntry>) {
        let (imports, job) = (self.api.imports.clone(), self.job.clone());
        let beating = tokio::spawn(async move {
            loop {
                tokio::time::sleep(IMPORT_BEAT).await;
                if let Err(error) = imports.beat(&job).await {
                    tracing::warn!(%error, "could not say an import is alive");
                }
            }
        });
        let result = match self.api.importing.clone().acquire_owned().await {
            Ok(_turn) => self.all(selected).await,
            Err(_) => Err(Error::Internal),
        };
        beating.abort();
        let why = result.err().map(|error| match error {
            Error::Unauthorized => "your sign-in expired; import again to continue".to_owned(),
            Error::NotFound => "the collection or a file is gone".to_owned(),
            other => other.to_string(),
        });
        if let Err(error) = self.api.imports.finish(&self.job, why.as_deref()).await {
            tracing::error!(%error, "could not record how an import ended");
        }
    }
}

/// A file an import did not index, and why.
#[derive(Serialize, Deserialize, ToSchema)]
pub(crate) struct LeftOut {
    pub(super) path: String,
    pub(super) reason: String,
}

/// A file indexed without some of its pages.
#[derive(Serialize, Deserialize, ToSchema)]
pub(crate) struct Incomplete {
    pub(super) path: String,
    pub(super) unread_pages: Vec<u32>,
}

/// What an import has to say about files that did not go in whole.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Report {
    pub(super) left_out: Vec<LeftOut>,
    pub(super) left_out_total: u64,
    pub(super) incomplete: Vec<Incomplete>,
    pub(super) incomplete_total: u64,
}
