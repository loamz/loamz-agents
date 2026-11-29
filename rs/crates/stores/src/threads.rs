//! Conversations: threads, their messages, and the runs that wrote the answers.

use std::time::{SystemTime, UNIX_EPOCH};

use loamz_agents_kernel::{Message, Role, Usage};
use sqlx::Row;

use crate::{Db, DbError};

fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis()),
    )
    .unwrap_or(i64::MAX)
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    pub workspace: String,
    pub title: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredMessage {
    pub id: String,
    pub role: Role,
    pub text: String,
    pub created_ms: i64,
}

/// A run that has been opened: the history to give the model, ending with what the person just said.
#[derive(Debug)]
pub struct RunStart {
    pub run_id: String,
    pub history: Vec<Message>,
}

/// How a run ended.
pub enum Finished<'a> {
    Completed { text: &'a str, usage: Usage },
    Failed { reason: &'a str },
}

/// A run still marked running after this long was lost with its server; it no longer holds its thread.
const STALE_MS: i64 = 10 * 60 * 1000;

#[derive(Clone)]
pub struct Threads {
    db: Db,
}

impl Threads {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// A new, empty thread of `owner` in `workspace`.
    pub async fn create(
        &self,
        workspace: &str,
        owner: &str,
        title: &str,
    ) -> Result<Thread, DbError> {
        let id = new_id();
        let now = now_ms();
        sqlx::query("INSERT INTO threads (id, workspace, owner, title, created_ms, updated_ms) VALUES ($1, $2, $3, $4, $5, $6)")
            .bind(&id)
            .bind(workspace)
            .bind(owner)
            .bind(title)
            .bind(now)
            .bind(now)
            .execute(self.db.pool())
            .await?;
        Ok(Thread {
            id,
            workspace: workspace.to_owned(),
            title: title.to_owned(),
            created_ms: now,
            updated_ms: now,
        })
    }

    /// The person's threads in the workspace, the one touched last first.
    pub async fn list(&self, workspace: &str, owner: &str) -> Result<Vec<Thread>, DbError> {
        let rows = sqlx::query("SELECT id, workspace, title, created_ms, updated_ms FROM threads WHERE workspace = $1 AND owner = $2 ORDER BY updated_ms DESC, id")
            .bind(workspace)
            .bind(owner)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter().map(thread_of).collect()
    }

    /// One thread, if it is the person's and in the workspace; otherwise `None`, whether or not it exists.
    pub async fn get(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
    ) -> Result<Option<Thread>, DbError> {
        let row = sqlx::query("SELECT id, workspace, title, created_ms, updated_ms FROM threads WHERE id = $1 AND workspace = $2 AND owner = $3")
            .bind(id)
            .bind(workspace)
            .bind(owner)
            .fetch_optional(self.db.pool())
            .await?;
        row.as_ref().map(thread_of).transpose()
    }

    /// The messages of the person's thread in order; `None` when it is not theirs.
    pub async fn messages(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
    ) -> Result<Option<Vec<StoredMessage>>, DbError> {
        if self.get(workspace, owner, id).await?.is_none() {
            return Ok(None);
        }
        let rows = sqlx::query(
            "SELECT id, role, body, created_ms FROM messages WHERE thread_id = $1 ORDER BY seq",
        )
        .bind(id)
        .fetch_all(self.db.pool())
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            let role: String = r.try_get("role")?;
            out.push(StoredMessage {
                id: r.try_get("id")?,
                role: Role::parse(&role).unwrap_or(Role::Assistant),
                text: r.try_get("body")?,
                created_ms: r.try_get("created_ms")?,
            });
        }
        Ok(Some(out))
    }

    /// Records what the person said and opens a run for the answer. `None` when the thread is not theirs; `Busy` while an earlier
    /// run of the thread is still going.
    pub async fn begin_run(
        &self,
        workspace: &str,
        owner: &str,
        thread: &str,
        text: &str,
        model: &str,
    ) -> Result<Result<RunStart, Busy>, DbError> {
        let Some(found) = self.get(workspace, owner, thread).await? else {
            return Ok(Err(Busy::NoSuchThread));
        };
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        // Runs lost with their server stop holding the thread.
        sqlx::query("UPDATE runs SET state = 'failed', failure = 'the server stopped before it finished', finished_ms = $1 WHERE thread_id = $2 AND state = 'running' AND started_ms < $3")
            .bind(now)
            .bind(thread)
            .bind(now - STALE_MS)
            .execute(&mut *tx)
            .await?;
        let running: i64 = sqlx::query(
            "SELECT COUNT(*) AS n FROM runs WHERE thread_id = $1 AND state = 'running'",
        )
        .bind(thread)
        .fetch_one(&mut *tx)
        .await?
        .try_get("n")?;
        if running > 0 {
            return Ok(Err(Busy::Running));
        }
        let run_id = new_id();
        sqlx::query("INSERT INTO runs (id, thread_id, state, model, input_tokens, output_tokens, failure, started_ms, finished_ms) VALUES ($1, $2, 'running', $3, 0, 0, '', $4, 0)")
            .bind(&run_id)
            .bind(thread)
            .bind(model)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let next: i64 =
            sqlx::query("SELECT COALESCE(MAX(seq), 0) + 1 AS n FROM messages WHERE thread_id = $1")
                .bind(thread)
                .fetch_one(&mut *tx)
                .await?
                .try_get("n")?;
        sqlx::query("INSERT INTO messages (id, thread_id, seq, role, body, run_id, created_ms) VALUES ($1, $2, $3, 'user', $4, $5, $6)")
            .bind(new_id())
            .bind(thread)
            .bind(next)
            .bind(text)
            .bind(&run_id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        // A thread's title is the start of what was first said in it.
        if found.title.is_empty() {
            sqlx::query("UPDATE threads SET title = $1 WHERE id = $2")
                .bind(text.chars().take(60).collect::<String>())
                .bind(thread)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("UPDATE threads SET updated_ms = $1 WHERE id = $2")
            .bind(now)
            .bind(thread)
            .execute(&mut *tx)
            .await?;
        let rows = sqlx::query("SELECT role, body FROM messages WHERE thread_id = $1 ORDER BY seq")
            .bind(thread)
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        let mut history = Vec::with_capacity(rows.len());
        for r in &rows {
            let role: String = r.try_get("role")?;
            history.push(Message::new(
                Role::parse(&role).unwrap_or(Role::Assistant),
                r.try_get::<String, _>("body")?,
            ));
        }
        Ok(Ok(RunStart { run_id, history }))
    }

    /// Closes a run: a completed one keeps the answer as a message of the thread.
    pub async fn finish_run(
        &self,
        thread: &str,
        run_id: &str,
        how: Finished<'_>,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        match how {
            Finished::Completed { text, usage } => {
                let next: i64 = sqlx::query(
                    "SELECT COALESCE(MAX(seq), 0) + 1 AS n FROM messages WHERE thread_id = $1",
                )
                .bind(thread)
                .fetch_one(&mut *tx)
                .await?
                .try_get("n")?;
                sqlx::query("INSERT INTO messages (id, thread_id, seq, role, body, run_id, created_ms) VALUES ($1, $2, $3, 'assistant', $4, $5, $6)")
                    .bind(new_id())
                    .bind(thread)
                    .bind(next)
                    .bind(text)
                    .bind(run_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("UPDATE runs SET state = 'completed', input_tokens = $1, output_tokens = $2, finished_ms = $3 WHERE id = $4")
                    .bind(i64::try_from(usage.input_tokens).unwrap_or(i64::MAX))
                    .bind(i64::try_from(usage.output_tokens).unwrap_or(i64::MAX))
                    .bind(now)
                    .bind(run_id)
                    .execute(&mut *tx)
                    .await?;
            }
            Finished::Failed { reason } => {
                sqlx::query("UPDATE runs SET state = 'failed', failure = $1, finished_ms = $2 WHERE id = $3")
                    .bind(reason)
                    .bind(now)
                    .bind(run_id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        sqlx::query("UPDATE threads SET updated_ms = $1 WHERE id = $2")
            .bind(now)
            .bind(thread)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Why a run could not be opened.
#[derive(Debug, PartialEq, Eq)]
pub enum Busy {
    /// The thread is not the person's, or does not exist: the same answer.
    NoSuchThread,
    /// An earlier run of the thread has not finished.
    Running,
}

fn thread_of(r: &sqlx::any::AnyRow) -> Result<Thread, DbError> {
    Ok(Thread {
        id: r.try_get("id")?,
        workspace: r.try_get("workspace")?,
        title: r.try_get("title")?,
        created_ms: r.try_get("created_ms")?,
        updated_ms: r.try_get("updated_ms")?,
    })
}
