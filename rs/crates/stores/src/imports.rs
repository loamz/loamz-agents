//! Imports of files into a collection. Every file is a task of its own, so files are read side by side, one that cannot be read does not
//! stop the others, and one whose server was lost is read again. The job only counts: it is over with its last file.

use loamz_agents_runtime::{End, Kind, Lane, Owned, TaskError};
use serde::{Deserialize, Serialize};
use sqlx::{AnyConnection, AssertSqlSafe, Row, any::AnyRow};

use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
    tasks::{LEASE_MS, NewTask, Progress, end, failed, hold, queue},
};

/// How many files left out, and how many read in part, a job names; the counts are of all of them.
const MAX_NAMED: usize = 200;

#[derive(Clone, Debug)]
pub struct ImportJob {
    pub id: String,
    pub collection: String,
    pub volume: String,
    pub path: String,
    /// `running`, `done` or `failed`.
    pub state: String,
    pub total: i64,
    pub done: i64,
    pub indexed: i64,
    pub unchanged: i64,
    pub report: Report,
    pub error: String,
    pub created_ms: i64,
    pub finished_ms: i64,
}

/// A file that was not indexed, and why.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LeftOut {
    pub path: String,
    pub reason: String,
}

/// A file that was indexed without some of its pages.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Incomplete {
    pub path: String,
    pub unread_pages: Vec<u32>,
}

/// What a job has to say about files that did not go in whole.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub left_out: Vec<LeftOut>,
    pub left_out_total: u64,
    pub incomplete: Vec<Incomplete>,
    pub incomplete_total: u64,
}

impl Report {
    fn add(&mut self, path: &str, outcome: &FileOutcome) {
        let unread = match outcome {
            FileOutcome::ImportAborted(_) => return,
            FileOutcome::LeftOut(reason) => {
                self.left_out_total += 1;
                if self.left_out.len() < MAX_NAMED {
                    self.left_out.push(LeftOut {
                        path: path.to_owned(),
                        reason: reason.clone(),
                    });
                    // Files end in any order; the report is read in the order of their names.
                    self.left_out.sort_by(|a, b| a.path.cmp(&b.path));
                }
                return;
            }
            FileOutcome::Indexed { unread } | FileOutcome::Unchanged { unread } => unread,
        };
        if !unread.is_empty() {
            self.incomplete_total += 1;
            if self.incomplete.len() < MAX_NAMED {
                self.incomplete.push(Incomplete {
                    path: path.to_owned(),
                    unread_pages: unread.clone(),
                });
                self.incomplete.sort_by(|a, b| a.path.cmp(&b.path));
            }
        }
    }
}

/// One file of an import, as its task has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportFile {
    pub path: String,
    pub size: i64,
}

/// What became of one file. `unread` are the pages of it that could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileOutcome {
    Indexed {
        unread: Vec<u32>,
    },
    Unchanged {
        unread: Vec<u32>,
    },
    LeftOut(String),
    /// The import cannot go on: files that were not begun never will be. What was indexed stays.
    ImportAborted(String),
}

#[derive(Clone, Copy, Debug)]
pub struct NewImport<'a> {
    pub workspace: &'a str,
    pub collection: &'a str,
    pub owner: &'a str,
    /// The server that has the owner's sign-in: files are read with it.
    pub server: &'a str,
    pub volume: &'a str,
    pub path: &'a str,
    pub files: &'a [ImportFile],
}

#[derive(Clone)]
pub struct Imports {
    db: Db,
}

const JOB: &str = "id, collection_id, volume, path, state, total, done, indexed, unchanged, report, error, created_ms, finished_ms";

fn job_from_row(row: &AnyRow) -> Result<ImportJob, DbError> {
    Ok(ImportJob {
        id: row.try_get("id")?,
        collection: row.try_get("collection_id")?,
        volume: row.try_get("volume")?,
        path: row.try_get("path")?,
        state: row.try_get("state")?,
        total: row.try_get("total")?,
        done: row.try_get("done")?,
        indexed: row.try_get("indexed")?,
        unchanged: row.try_get("unchanged")?,
        report: serde_json::from_str(&row.try_get::<String, _>("report")?).unwrap_or_default(),
        error: row.try_get("error")?,
        created_ms: row.try_get("created_ms")?,
        finished_ms: row.try_get("finished_ms")?,
    })
}

/// Counts a file. Counting comes before reporting: it holds the job's row, so that two files that end at once do not write over each
/// other's report. A job that failed, or whose collection was deleted, has no more to say.
async fn record_outcome(
    tx: &mut AnyConnection,
    job: &str,
    path: &str,
    outcome: &FileOutcome,
    now: i64,
) -> Result<(), DbError> {
    let is = |yes: bool| i64::from(yes);
    let Some(row) = sqlx::query("UPDATE import_jobs SET done = done + 1, indexed = indexed + $1, unchanged = unchanged + $2, state = CASE WHEN done + 1 >= total THEN 'done' ELSE state END, finished_ms = CASE WHEN done + 1 >= total THEN $3 ELSE 0 END WHERE id = $4 AND state = 'running' RETURNING report")
        .bind(is(matches!(outcome, FileOutcome::Indexed { .. })))
        .bind(is(matches!(outcome, FileOutcome::Unchanged { .. })))
        .bind(now)
        .bind(job)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(());
    };
    let report: String = row.try_get("report")?;
    let mut report: Report = serde_json::from_str(&report).unwrap_or_default();
    report.add(path, outcome);
    sqlx::query("UPDATE import_jobs SET report = $1 WHERE id = $2")
        .bind(serde_json::to_string(&report)?)
        .bind(job)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

impl Imports {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Opens a job with a task for every file, or `None` while another import of the collection is running.
    pub async fn start(&self, new: &NewImport<'_>) -> Result<Option<ImportJob>, DbError> {
        let (id, now) = (new_id(), now_ms());
        let total = i64::try_from(new.files.len()).unwrap_or(i64::MAX);
        let (state, finished) = if total == 0 {
            ("done", now)
        } else {
            ("running", 0)
        };
        let mut tx = self.db.change(new.workspace).await?;
        let inserted = sqlx::query("INSERT INTO import_jobs (id, collection_id, owner, volume, path, state, total, created_ms, finished_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT DO NOTHING")
            .bind(&id)
            .bind(new.collection)
            .bind(new.owner)
            .bind(new.volume)
            .bind(new.path)
            .bind(state)
            .bind(total)
            .bind(now)
            .bind(finished)
            .execute(&mut *tx)
            .await?;
        if inserted.rows_affected() == 0 {
            return Ok(None);
        }
        for file in new.files {
            let task = NewTask {
                workspace: new.workspace,
                kind: Kind::Import,
                subject: &id,
                line: None,
                lane: Lane::Import,
                due_ms: None,
                person: Some((new.owner, new.server)),
                pinned: &serde_json::to_string(file)?,
            };
            queue(&self.db, &mut tx, &task).await?;
        }
        audit::record(
            &mut tx,
            now,
            new.owner,
            "collection.import",
            new.collection,
            new.volume,
        )
        .await?;
        tx.commit().await?;
        self.job(&id).await
    }

    /// Saves what became of a file and ends its task; with the last file, or when it cannot go on, also the job.
    pub async fn finish_file(
        &self,
        owned: &Owned,
        job: &str,
        path: &str,
        outcome: &FileOutcome,
    ) -> Result<(), TaskError> {
        let mut tx = self.db.pool().begin().await.map_err(failed)?;
        let progress = Progress {
            made: true,
            ..Progress::default()
        };
        let held = hold(&self.db, &mut tx, owned, progress).await?;
        if let FileOutcome::ImportAborted(why) = outcome {
            self.abort_import(&mut tx, job, why).await.map_err(failed)?;
        } else {
            record_outcome(&mut tx, job, path, outcome, held.now_ms)
                .await
                .map_err(failed)?;
        }
        let how = match outcome {
            FileOutcome::LeftOut(why) | FileOutcome::ImportAborted(why) => End::Failed(why.clone()),
            FileOutcome::Indexed { .. } | FileOutcome::Unchanged { .. } => End::Done,
        };
        end(&self.db, &mut tx, owned, &how).await?;
        tx.commit().await.map_err(failed)
    }

    async fn abort_import(
        &self,
        tx: &mut AnyConnection,
        job: &str,
        why: &str,
    ) -> Result<(), DbError> {
        let now = self.db.engine.now();
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE import_jobs SET state = 'failed', error = $1, finished_ms = {now} WHERE id = $2 AND state = 'running'"
        )))
        .bind(why)
        .bind(job)
        .execute(&mut *tx)
        .await?;
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE tasks SET state = 'stopped', stop = 1, finished_ms = {now} WHERE subject = $1 AND state = 'queued'"
        )))
        .bind(job)
        .execute(&mut *tx)
        .await?;
        Ok(())
    }

    /// The owner is back, at `server`: files that wait for a server that is gone are read there.
    pub async fn move_to_server(&self, job: &str, server: &str) -> Result<(), DbError> {
        let now = self.db.engine.now();
        let mut tx = self.db.pool().begin().await?;
        let moved = sqlx::query(AssertSqlSafe(format!(
            "UPDATE tasks SET bound = $1 WHERE subject = $2 AND state IN ('queued', 'running') AND bound <> $1 \
             AND bound NOT IN (SELECT id FROM servers WHERE seen_ms > {now} - {LEASE_MS})"
        )))
        .bind(server)
        .bind(job)
        .execute(&mut *tx)
        .await?;
        if moved.rows_affected() > 0 {
            self.db.ring(&mut tx, Lane::Import).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// A job by its id, whoever asks.
    pub async fn job(&self, id: &str) -> Result<Option<ImportJob>, DbError> {
        let sql = format!("SELECT {JOB} FROM import_jobs WHERE id = $1");
        sqlx::query(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(self.db.pool())
            .await?
            .as_ref()
            .map(job_from_row)
            .transpose()
    }

    /// The collection's latest imports, newest first.
    pub async fn list(&self, collection: &str) -> Result<Vec<ImportJob>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {JOB} FROM import_jobs WHERE collection_id = $1 ORDER BY created_ms DESC, id LIMIT 20"
        )))
        .bind(collection)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(job_from_row)
        .collect()
    }
}
