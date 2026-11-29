//! How far each import of files into a collection got. The work itself runs in the server that accepted it; a job whose server has
//! gone quiet is read as failed, and what it had indexed stays.

use sqlx::{AssertSqlSafe, Row, any::AnyRow};

use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
};

/// A job that has not said it is alive for this long was lost with its server.
const LOST_MS: i64 = 30 * 1000;

#[derive(Clone, Debug)]
pub struct ImportJob {
    pub id: String,
    pub volume: String,
    pub path: String,
    /// `running`, `done` or `failed`.
    pub state: String,
    pub total: i64,
    pub done: i64,
    pub indexed: i64,
    pub unchanged: i64,
    /// What was left out and what was read only in part, as the server wrote it.
    pub report: String,
    pub error: String,
    pub created_ms: i64,
    pub finished_ms: i64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    pub done: i64,
    pub indexed: i64,
    pub unchanged: i64,
}

#[derive(Clone)]
pub struct Imports {
    db: Db,
}

const JOB: &str = "id, volume, path, state, total, done, indexed, unchanged, report, error, created_ms, finished_ms";

fn job(row: &AnyRow) -> Result<ImportJob, DbError> {
    Ok(ImportJob {
        id: row.try_get("id")?,
        volume: row.try_get("volume")?,
        path: row.try_get("path")?,
        state: row.try_get("state")?,
        total: row.try_get("total")?,
        done: row.try_get("done")?,
        indexed: row.try_get("indexed")?,
        unchanged: row.try_get("unchanged")?,
        report: row.try_get("report")?,
        error: row.try_get("error")?,
        created_ms: row.try_get("created_ms")?,
        finished_ms: row.try_get("finished_ms")?,
    })
}

impl Imports {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Opens a job, or `None` while another import of the collection is running.
    pub async fn start(
        &self,
        workspace: &str,
        collection: &str,
        owner: &str,
        volume: &str,
        path: &str,
        total: i64,
    ) -> Result<Option<ImportJob>, DbError> {
        self.close_lost(collection).await?;
        let (id, now) = (new_id(), now_ms());
        let mut tx = self.db.change(workspace).await?;
        let inserted = sqlx::query("INSERT INTO import_jobs (id, collection_id, owner, volume, path, state, total, created_ms, heartbeat_ms) VALUES ($1, $2, $3, $4, $5, 'running', $6, $7, $7) ON CONFLICT DO NOTHING")
            .bind(&id)
            .bind(collection)
            .bind(owner)
            .bind(volume)
            .bind(path)
            .bind(total)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        if inserted.rows_affected() == 0 {
            return Ok(None);
        }
        audit::record(&mut tx, now, owner, "collection.import", collection, volume).await?;
        tx.commit().await?;
        self.get(collection, &id).await
    }

    async fn close_lost(&self, collection: &str) -> Result<(), DbError> {
        let now = now_ms();
        sqlx::query("UPDATE import_jobs SET state = 'failed', error = 'the server stopped before it finished; import again to continue', finished_ms = $1 WHERE collection_id = $2 AND state = 'running' AND heartbeat_ms < $3")
            .bind(now)
            .bind(collection)
            .bind(now - LOST_MS)
            .execute(self.db.pool())
            .await?;
        Ok(())
    }

    /// Says the job is still being worked on.
    pub async fn beat(&self, id: &str) -> Result<(), DbError> {
        sqlx::query("UPDATE import_jobs SET heartbeat_ms = $1 WHERE id = $2 AND state = 'running'")
            .bind(now_ms())
            .bind(id)
            .execute(self.db.pool())
            .await?;
        Ok(())
    }

    pub async fn progress(&self, id: &str, at: Progress, report: &str) -> Result<(), DbError> {
        sqlx::query("UPDATE import_jobs SET done = $1, indexed = $2, unchanged = $3, report = $4, heartbeat_ms = $5 WHERE id = $6 AND state = 'running'")
            .bind(at.done)
            .bind(at.indexed)
            .bind(at.unchanged)
            .bind(report)
            .bind(now_ms())
            .bind(id)
            .execute(self.db.pool())
            .await?;
        Ok(())
    }

    /// Ends the job: done, or failed for `error`.
    pub async fn finish(&self, id: &str, error: Option<&str>) -> Result<(), DbError> {
        sqlx::query("UPDATE import_jobs SET state = $1, error = $2, finished_ms = $3 WHERE id = $4 AND state = 'running'")
            .bind(if error.is_some() { "failed" } else { "done" })
            .bind(error.unwrap_or_default())
            .bind(now_ms())
            .bind(id)
            .execute(self.db.pool())
            .await?;
        Ok(())
    }

    pub async fn get(&self, collection: &str, id: &str) -> Result<Option<ImportJob>, DbError> {
        self.close_lost(collection).await?;
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {JOB} FROM import_jobs WHERE collection_id = $1 AND id = $2"
        )))
        .bind(collection)
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?
        .as_ref()
        .map(job)
        .transpose()
    }

    /// The collection's latest imports, newest first.
    pub async fn list(&self, collection: &str) -> Result<Vec<ImportJob>, DbError> {
        self.close_lost(collection).await?;
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {JOB} FROM import_jobs WHERE collection_id = $1 ORDER BY created_ms DESC, id LIMIT 20"
        )))
        .bind(collection)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(job)
        .collect()
    }
}
