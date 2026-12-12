//! Conversations: threads, their messages, and the runs that wrote the answers.

use loamz_agents_kernel::{Message, Role, ToolCall, Usage};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    Db, DbError, audit, budgets,
    clock::{new_id, now_ms},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    pub workspace: String,
    pub title: String,
    /// The agent it talks to; empty for the plain assistant.
    pub agent_id: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

/// A file sent with a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageFile {
    /// Its path in the conversation's folder.
    pub path: String,
    /// What the model reads of a file it cannot take as it is, read once when it was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

fn parse_files(json: &str) -> Vec<MessageFile> {
    serde_json::from_str(json).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredMessage {
    pub id: String,
    pub role: Role,
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub call_id: Option<String>,
    pub failed: bool,
    pub files: Vec<MessageFile>,
    pub created_ms: i64,
}

/// What the person said: their words, and the files sent with them.
#[derive(Clone, Copy, Debug)]
pub struct Said<'a> {
    pub text: &'a str,
    pub files: &'a [MessageFile],
}

impl<'a> From<&'a str> for Said<'a> {
    fn from(text: &'a str) -> Self {
        Self { text, files: &[] }
    }
}

/// Which agent, at which version, a run is for (both empty or zero for the plain assistant).
#[derive(Clone, Debug, Default)]
pub struct RunAgent {
    pub id: String,
    pub version: i64,
}

/// A run that has been opened: the history to give the model, ending with what the person just said.
#[derive(Debug)]
pub struct RunStart {
    pub run_id: String,
    pub history: Vec<Message>,
    /// Which messages of the history came with files: the index of each, and its files.
    pub files: Vec<(usize, Vec<MessageFile>)>,
}

/// How a run ended.
pub enum Finished<'a> {
    /// `transcript` is what the run added to the conversation: the assistant's turns, the tools' answers and the final answer.
    Completed {
        transcript: &'a [Message],
        usage: Usage,
    },
    Failed {
        reason: &'a str,
    },
}

/// Why a run could not be opened.
#[derive(Debug, PartialEq, Eq)]
pub enum Busy {
    /// The thread is not the person's, or does not exist: the same answer.
    NoSuchThread,
    /// An earlier run of the thread has not finished.
    Running,
    /// The workspace has used what its budget over this window allows.
    OverBudget(budgets::Window),
}

/// How deleting a thread went.
#[derive(Debug, PartialEq, Eq)]
pub enum Deletion {
    Done,
    /// It is not the person's, or does not exist: the same answer.
    NotFound,
    /// A run is still answering; it was told to stop.
    Busy,
}

/// A run whose server has not said it is alive for this long was lost with it; it no longer holds its thread.
pub(crate) const STALE_MS: i64 = 20 * 1000;

/// One thing a run did, as it was written down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub seq: i64,
    pub kind: String,
    pub data: String,
}

/// The events that end a run.
pub const TERMINAL: [&str; 2] = ["run.completed", "run.failed"];

#[derive(Clone)]
pub struct Threads {
    db: Db,
    /// What a run holds back from the workspace's budget while it runs (tokens).
    reserve: i64,
}

fn thread_of(r: &sqlx::any::AnyRow) -> Result<Thread, DbError> {
    Ok(Thread {
        id: r.try_get("id")?,
        workspace: r.try_get("workspace")?,
        title: r.try_get("title")?,
        agent_id: r.try_get("agent_id")?,
        created_ms: r.try_get("created_ms")?,
        updated_ms: r.try_get("updated_ms")?,
    })
}

const THREAD: &str = "id, workspace, title, agent_id, created_ms, updated_ms";

fn parse_calls(text: &str) -> Vec<ToolCall> {
    serde_json::from_str(text).unwrap_or_default()
}

impl Threads {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db, reserve: 0 }
    }

    /// Runs hold back this many tokens of the workspace's budget while they go, and settle to what they used.
    #[must_use]
    pub fn reserving(mut self, tokens: i64) -> Self {
        self.reserve = tokens;
        self
    }

    /// A new, empty thread of `owner` in `workspace`, with `agent_id` (empty for the plain assistant).
    pub async fn create(
        &self,
        workspace: &str,
        owner: &str,
        title: &str,
        agent_id: &str,
    ) -> Result<Thread, DbError> {
        let id = new_id();
        let now = now_ms();
        sqlx::query("INSERT INTO threads (id, workspace, owner, title, agent_id, created_ms, updated_ms) VALUES ($1, $2, $3, $4, $5, $6, $7)")
            .bind(&id)
            .bind(workspace)
            .bind(owner)
            .bind(title)
            .bind(agent_id)
            .bind(now)
            .bind(now)
            .execute(self.db.pool())
            .await?;
        Ok(Thread {
            id,
            workspace: workspace.to_owned(),
            title: title.to_owned(),
            agent_id: agent_id.to_owned(),
            created_ms: now,
            updated_ms: now,
        })
    }

    /// The person's threads in the workspace, the one touched last first.
    pub async fn list(&self, workspace: &str, owner: &str) -> Result<Vec<Thread>, DbError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {THREAD} FROM threads WHERE workspace = $1 AND owner = $2 ORDER BY updated_ms DESC, id")))
            .bind(workspace)
            .bind(owner)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter().map(thread_of).collect()
    }

    /// Renames the person's thread; `false` when it is not theirs. The order of the list does not change.
    pub async fn rename(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
        title: &str,
    ) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let changed = sqlx::query(
            "UPDATE threads SET title = $1 WHERE id = $2 AND workspace = $3 AND owner = $4",
        )
        .bind(title)
        .bind(id)
        .bind(workspace)
        .bind(owner)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if changed > 0 {
            audit::record(&mut tx, now_ms(), owner, "thread.rename", id, "").await?;
        }
        tx.commit().await?;
        Ok(changed > 0)
    }

    /// Deletes what was said in the person's thread. The runs stay with their token counts, as when a person is erased, so deleting
    /// cannot give budget back; the thread no longer has an owner or a title. A run still going is told to stop and the answer is
    /// `Busy`: ask again.
    pub async fn delete(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
    ) -> Result<Deletion, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let found =
            sqlx::query("SELECT id FROM threads WHERE id = $1 AND workspace = $2 AND owner = $3")
                .bind(id)
                .bind(workspace)
                .bind(owner)
                .fetch_optional(&mut *tx)
                .await?;
        if found.is_none() {
            return Ok(Deletion::NotFound);
        }
        let stopping = sqlx::query("UPDATE runs SET cancel_requested = 1 WHERE thread_id = $1 AND state = 'running' AND heartbeat_ms >= $2")
            .bind(id)
            .bind(now - STALE_MS)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if stopping > 0 {
            audit::record(&mut tx, now, owner, "thread.delete.stopping", id, "").await?;
            tx.commit().await?;
            return Ok(Deletion::Busy);
        }
        for sql in [
            "DELETE FROM run_events WHERE run_id IN (SELECT id FROM runs WHERE thread_id = $1)",
            "DELETE FROM messages WHERE thread_id = $1",
            "UPDATE runs SET failure = '' WHERE thread_id = $1",
            "UPDATE threads SET title = '', owner = 'erased' WHERE id = $1",
        ] {
            sqlx::query(sql).bind(id).execute(&mut *tx).await?;
        }
        audit::record(&mut tx, now, owner, "thread.delete", id, "").await?;
        tx.commit().await?;
        Ok(Deletion::Done)
    }

    /// One thread, if it is the person's and in the workspace; otherwise `None`, whether or not it exists.
    pub async fn get(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
    ) -> Result<Option<Thread>, DbError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {THREAD} FROM threads WHERE id = $1 AND workspace = $2 AND owner = $3"
        )))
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
        let rows = sqlx::query("SELECT id, role, body, calls, call_id, failed, files, created_ms FROM messages WHERE thread_id = $1 ORDER BY seq")
            .bind(id)
            .fetch_all(self.db.pool())
            .await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            let role: String = r.try_get("role")?;
            let call_id: String = r.try_get("call_id")?;
            out.push(StoredMessage {
                id: r.try_get("id")?,
                role: Role::parse(&role).unwrap_or(Role::Assistant),
                text: r.try_get("body")?,
                calls: parse_calls(&r.try_get::<String, _>("calls")?),
                call_id: (!call_id.is_empty()).then_some(call_id),
                failed: r.try_get::<i64, _>("failed")? != 0,
                files: parse_files(&r.try_get::<String, _>("files")?),
                created_ms: r.try_get("created_ms")?,
            });
        }
        Ok(Some(out))
    }

    /// Records what the person said and opens a run for the answer. `Err(NoSuchThread)` when the thread is not theirs; `Err(Running)`
    /// while an earlier run of the thread is still going.
    pub async fn begin_run(
        &self,
        workspace: &str,
        owner: &str,
        thread: &str,
        said: impl Into<Said<'_>> + Send,
        model: &str,
        agent: &RunAgent,
    ) -> Result<Result<RunStart, Busy>, DbError> {
        let Said { text, files } = said.into();
        let Some(found) = self.get(workspace, owner, thread).await? else {
            return Ok(Err(Busy::NoSuchThread));
        };
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        // Runs lost with their server stop holding the thread.
        sqlx::query("UPDATE runs SET state = 'failed', failure = 'the server stopped before it finished', finished_ms = $1 WHERE thread_id = $2 AND state = 'running' AND heartbeat_ms < $3")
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
        if let Some(window) = budgets::over(&mut tx, workspace, now, self.reserve).await? {
            return Ok(Err(Busy::OverBudget(window)));
        }
        let run_id = new_id();
        sqlx::query("INSERT INTO runs (id, thread_id, state, model, input_tokens, output_tokens, failure, started_ms, finished_ms, agent_id, agent_version, heartbeat_ms, reserved_tokens) VALUES ($1, $2, 'running', $3, 0, 0, '', $4, 0, $5, $6, $4, $7)")
            .bind(&run_id)
            .bind(thread)
            .bind(model)
            .bind(now)
            .bind(&agent.id)
            .bind(agent.version)
            .bind(self.reserve)
            .execute(&mut *tx)
            .await?;
        let detail = format!(
            "thread {thread}, agent {} version {}",
            agent.id, agent.version
        );
        audit::record(&mut tx, now, owner, "run.start", &run_id, &detail).await?;
        insert_message(
            &mut tx,
            thread,
            &run_id,
            &Message::new(Role::User, text),
            files,
            now,
        )
        .await?;
        // A thread's title is the start of what was first said in it.
        if found.title.is_empty() {
            let first = if text.trim().is_empty() {
                files.first().map_or("", |f| f.path.as_str())
            } else {
                text
            };
            sqlx::query("UPDATE threads SET title = $1 WHERE id = $2")
                .bind(first.chars().take(60).collect::<String>())
                .bind(thread)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("UPDATE threads SET updated_ms = $1 WHERE id = $2")
            .bind(now)
            .bind(thread)
            .execute(&mut *tx)
            .await?;
        let rows = sqlx::query(
            "SELECT role, body, calls, call_id, failed, files FROM messages WHERE thread_id = $1 ORDER BY seq",
        )
        .bind(thread)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut history = Vec::with_capacity(rows.len());
        let mut sent = Vec::new();
        for r in &rows {
            let files = parse_files(&r.try_get::<String, _>("files")?);
            if !files.is_empty() {
                sent.push((history.len(), files));
            }
            let role: String = r.try_get("role")?;
            let call_id: String = r.try_get("call_id")?;
            history.push(Message {
                role: Role::parse(&role).unwrap_or(Role::Assistant),
                text: r.try_get("body")?,
                calls: parse_calls(&r.try_get::<String, _>("calls")?),
                call_id: (!call_id.is_empty()).then_some(call_id),
                failed: r.try_get::<i64, _>("failed")? != 0,
                attachments: Vec::new(),
            });
        }
        Ok(Ok(RunStart {
            run_id,
            history,
            files: sent,
        }))
    }

    /// Closes a run in one transaction: what it added to the conversation (when it completed), how it ended, the event that says so
    /// (`terminal`, the data of `run.completed` or `run.failed`) and the audit entry.
    pub async fn finish_run(
        &self,
        workspace: &str,
        owner: &str,
        thread: &str,
        run_id: &str,
        how: Finished<'_>,
        terminal: &str,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let (kind, action) = match how {
            Finished::Completed { transcript, usage } => {
                for m in transcript {
                    insert_message(&mut tx, thread, run_id, m, &[], now).await?;
                }
                sqlx::query("UPDATE runs SET state = 'completed', input_tokens = $1, output_tokens = $2, finished_ms = $3 WHERE id = $4")
                    .bind(i64::try_from(usage.input_tokens).unwrap_or(i64::MAX))
                    .bind(i64::try_from(usage.output_tokens).unwrap_or(i64::MAX))
                    .bind(now)
                    .bind(run_id)
                    .execute(&mut *tx)
                    .await?;
                ("run.completed", "run.complete")
            }
            Finished::Failed { reason } => {
                sqlx::query("UPDATE runs SET state = 'failed', failure = $1, finished_ms = $2 WHERE id = $3")
                    .bind(reason)
                    .bind(now)
                    .bind(run_id)
                    .execute(&mut *tx)
                    .await?;
                ("run.failed", "run.fail")
            }
        };
        append(&mut tx, run_id, kind, terminal, now).await?;
        audit::record(&mut tx, now, owner, action, run_id, thread).await?;
        sqlx::query("UPDATE threads SET updated_ms = $1 WHERE id = $2")
            .bind(now)
            .bind(thread)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Writes one thing a run did.
    pub async fn append_event(&self, run_id: &str, kind: &str, data: &str) -> Result<(), DbError> {
        let mut tx = self.db.pool().begin().await?;
        append(&mut tx, run_id, kind, data, now_ms()).await?;
        tx.commit().await?;
        Ok(())
    }

    /// A run's events after `after`, oldest first; `None` when the thread is not the person's or the run is not its.
    pub async fn events_after(
        &self,
        workspace: &str,
        owner: &str,
        thread: &str,
        run_id: &str,
        after: i64,
    ) -> Result<Option<Vec<Event>>, DbError> {
        let found = sqlx::query("SELECT COUNT(*) AS n FROM runs r JOIN threads t ON t.id = r.thread_id WHERE r.id = $1 AND t.id = $2 AND t.workspace = $3 AND t.owner = $4")
            .bind(run_id)
            .bind(thread)
            .bind(workspace)
            .bind(owner)
            .fetch_one(self.db.pool())
            .await?
            .try_get::<i64, _>("n")?;
        if found == 0 {
            return Ok(None);
        }
        let rows = sqlx::query(
            "SELECT seq, kind, data FROM run_events WHERE run_id = $1 AND seq > $2 ORDER BY seq",
        )
        .bind(run_id)
        .bind(after)
        .fetch_all(self.db.pool())
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            out.push(Event {
                seq: r.try_get("seq")?,
                kind: r.try_get("kind")?,
                data: r.try_get("data")?,
            });
        }
        Ok(Some(out))
    }

    /// The run of the thread that is going now, if any.
    pub async fn running_run(
        &self,
        workspace: &str,
        owner: &str,
        thread: &str,
    ) -> Result<Option<String>, DbError> {
        let row = sqlx::query("SELECT r.id FROM runs r JOIN threads t ON t.id = r.thread_id WHERE t.id = $1 AND t.workspace = $2 AND t.owner = $3 AND r.state = 'running' ORDER BY r.started_ms DESC LIMIT 1")
            .bind(thread)
            .bind(workspace)
            .bind(owner)
            .fetch_optional(self.db.pool())
            .await?;
        row.map(|r| r.try_get("id").map_err(DbError::from))
            .transpose()
    }

    /// Asks for the running run of the person's thread to stop, whichever server is working on it. `false` when none is going.
    pub async fn request_stop(
        &self,
        workspace: &str,
        owner: &str,
        thread: &str,
    ) -> Result<bool, DbError> {
        let Some(run) = self.running_run(workspace, owner, thread).await? else {
            return Ok(false);
        };
        let mut tx = self.db.change(workspace).await?;
        sqlx::query("UPDATE runs SET cancel_requested = 1 WHERE id = $1 AND state = 'running'")
            .bind(&run)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now_ms(), owner, "run.stop", &run, thread).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Says the server working on a run is alive, and whether the run has been asked to stop.
    pub async fn heartbeat(&self, run_id: &str) -> Result<bool, DbError> {
        sqlx::query("UPDATE runs SET heartbeat_ms = $1 WHERE id = $2")
            .bind(now_ms())
            .bind(run_id)
            .execute(self.db.pool())
            .await?;
        let stop: i64 = sqlx::query("SELECT cancel_requested FROM runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(self.db.pool())
            .await?
            .try_get("cancel_requested")?;
        Ok(stop != 0)
    }
}

async fn append(
    tx: &mut sqlx::AnyConnection,
    run_id: &str,
    kind: &str,
    data: &str,
    now: i64,
) -> Result<(), DbError> {
    let next: i64 =
        sqlx::query("SELECT COALESCE(MAX(seq), 0) + 1 AS n FROM run_events WHERE run_id = $1")
            .bind(run_id)
            .fetch_one(&mut *tx)
            .await?
            .try_get("n")?;
    sqlx::query(
        "INSERT INTO run_events (run_id, seq, kind, data, created_ms) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(run_id)
    .bind(next)
    .bind(kind)
    .bind(data)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

async fn insert_message(
    tx: &mut sqlx::AnyConnection,
    thread: &str,
    run_id: &str,
    m: &Message,
    files: &[MessageFile],
    now: i64,
) -> Result<(), DbError> {
    let next: i64 =
        sqlx::query("SELECT COALESCE(MAX(seq), 0) + 1 AS n FROM messages WHERE thread_id = $1")
            .bind(thread)
            .fetch_one(&mut *tx)
            .await?
            .try_get("n")?;
    sqlx::query("INSERT INTO messages (id, thread_id, seq, role, body, run_id, created_ms, calls, call_id, failed, files) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)")
        .bind(new_id())
        .bind(thread)
        .bind(next)
        .bind(m.role.as_str())
        .bind(&m.text)
        .bind(run_id)
        .bind(now)
        .bind(serde_json::to_string(&m.calls).unwrap_or_else(|_| "[]".into()))
        .bind(m.call_id.clone().unwrap_or_default())
        .bind(i64::from(m.failed))
        .bind(serde_json::to_string(files).unwrap_or_else(|_| "[]".into()))
        .execute(&mut *tx)
        .await?;
    Ok(())
}
