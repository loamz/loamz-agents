//! Reading a conversation for the model includes the provider's original
//! messages. The transcript for people omits that private representation.

use super::Sessions;
use crate::DbError;
use loamz_agents_kernel::{
    Cause, Conversation, Entry, Measured, Message, Operation, Recovery, Role, SentFile, Session,
    Standing, ToolCall,
};
use sqlx::{AnyConnection, AssertSqlSafe, Row, any::AnyRow};

/// Only the turn owner may allocate a sequence number for this message.
pub(super) async fn append_message(
    tx: &mut AnyConnection,
    session: &str,
    task: &str,
    entry: &Entry,
) -> Result<(), DbError> {
    let message = &entry.message;
    sqlx::query("INSERT INTO messages (id, session_id, seq, role, cause, body, calls, call_id, failed, task_id, created_ms, files, original) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)")
        .bind(&entry.id)
        .bind(session)
        .bind(entry.seq)
        .bind(message.role.as_str())
        .bind(entry.cause.as_str())
        .bind(&message.text)
        .bind(serde_json::to_string(&message.calls)?)
        .bind(message.call_id.as_deref().unwrap_or_default())
        .bind(i64::from(message.failed))
        .bind(task)
        .bind(entry.at_ms)
        .bind(serde_json::to_string(&entry.files)?)
        .bind(message.original.as_ref().map(serde_json::to_string).transpose()?.unwrap_or_default())
        .execute(tx)
        .await?;
    Ok(())
}

pub(super) fn files(row: &AnyRow) -> Result<Vec<SentFile>, DbError> {
    Ok(serde_json::from_str(&row.try_get::<String, _>("files")?)?)
}

fn entry(row: &AnyRow) -> Result<Entry, DbError> {
    let call_id: String = row.try_get("call_id")?;
    let mut message = Message::new(
        Role::parse(&row.try_get::<String, _>("role")?).unwrap_or(Role::Assistant),
        row.try_get::<String, _>("body")?,
    );
    message.calls = serde_json::from_str(&row.try_get::<String, _>("calls")?)?;
    message.call_id = (!call_id.is_empty()).then_some(call_id);
    message.failed = row.try_get::<i64, _>("failed")? != 0;
    let original: String = row.try_get("original")?;
    if !original.is_empty() {
        message.original = Some(serde_json::from_str(&original)?);
    }
    Ok(Entry {
        id: row.try_get("id")?,
        seq: row.try_get("seq")?,
        cause: Cause::parse(&row.try_get::<String, _>("cause")?).unwrap_or(Cause::Event),
        at_ms: row.try_get("created_ms")?,
        message,
        files: files(row)?,
    })
}

const ENTRY: &str = "id, seq, role, cause, body, calls, call_id, failed, created_ms, files";
/// The same for people: how the model put it is for the model only.
const HIDE_ORIGINAL: &str = "'' AS original";

/// The calls of a session that are not answered yet, in the order they were asked for.
pub(super) async fn pending_operations(
    tx: &mut AnyConnection,
    session: &str,
) -> Result<Vec<Operation>, DbError> {
    sqlx::query("SELECT id, call_id, tool, arguments, tool_hash, recovery, standing, tries FROM operations WHERE session_id = $1 AND standing <> 'done' ORDER BY seq, place")
        .bind(session)
        .fetch_all(tx)
        .await?
        .iter()
        .map(|row| {
            Ok(Operation {
                id: row.try_get("id")?,
                call: ToolCall {
                    id: row.try_get("call_id")?,
                    name: row.try_get("tool")?,
                    arguments: serde_json::from_str(&row.try_get::<String, _>("arguments")?)?,
                },
                // What cannot be read must not be run.
                standing: Standing::parse(&row.try_get::<String, _>("standing")?)
                    .unwrap_or(Standing::Unsure),
                recovery: Recovery::parse(&row.try_get::<String, _>("recovery")?),
                tool_hash: row.try_get("tool_hash")?,
                tries: row.try_get("tries")?,
            })
        })
        .collect()
}

impl Sessions {
    /// Everything that was said after `seq`, in order.
    pub async fn said_after(&self, session: &str, seq: i64) -> Result<Vec<Entry>, DbError> {
        self.entries(session, seq, HIDE_ORIGINAL).await
    }

    async fn entries(
        &self,
        session: &str,
        seq: i64,
        original: &str,
    ) -> Result<Vec<Entry>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {ENTRY}, {original} FROM messages WHERE session_id = $1 AND seq > $2 ORDER BY seq"
        )))
        .bind(session)
        .bind(seq)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(entry)
        .collect()
    }

    /// What a turn needs to show the model.
    pub(super) async fn load_conversation(&self, id: &str) -> Result<Conversation, DbError> {
        let row = sqlx::query("SELECT workspace, agent, owner, pinned, version, notes, summary, summary_to, measured, measured_to FROM sessions WHERE id = $1")
            .bind(id)
            .fetch_one(self.db.pool())
            .await?;
        Ok(Conversation {
            session: Session {
                id: id.to_owned(),
                workspace: row.try_get("workspace")?,
                agent: row.try_get("agent")?,
                owner: row.try_get("owner")?,
                pinned: row.try_get("pinned")?,
                version: row.try_get("version")?,
                notes: row.try_get("notes")?,
                summary: row.try_get("summary")?,
                measured: Measured {
                    tokens: u64::try_from(row.try_get::<i64, _>("measured")?).unwrap_or_default(),
                    upto: row.try_get("measured_to")?,
                },
            },
            entries: self
                .entries(id, row.try_get("summary_to")?, "original")
                .await?,
        })
    }
}
