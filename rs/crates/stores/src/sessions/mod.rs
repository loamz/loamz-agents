//! Agents' sessions in the database: who they are, what wakes them, what a person has to decide, and every step of their turns.

mod always_on;
mod chats;
mod requests;
mod save;
mod schedules;
mod wakes;
mod writer;

pub(crate) use always_on::PAUSED_DUE_MS;
pub use always_on::{AlwaysOn, AlwaysOnChange, Audience};
pub use chats::{Deletion, Doing, Talk};
pub use requests::MAX_REQUEST_DEPTH;
pub(crate) use schedules::put_next;
pub use wakes::{MAX_WAITING, NewMessage, Sent};
pub(crate) use wakes::{Wake, put};

use loamz_agents_kernel::{
    Cause, Conversation, Entry, Measured, Message, Operation, Recovery, Role, SentFile, Session,
    Standing, ToolCall,
};
use loamz_agents_runtime::{Kind, Lane};
use sqlx::{AnyConnection, AssertSqlSafe, Row, any::AnyRow};

use crate::{
    Db, DbError,
    clock::new_id,
    tasks::{NewTask, Tasks},
};

/// Whose work a session is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    /// A person's conversation. It works with their sign-in, so only while they are there.
    Chat,
    /// An agent that works by itself, as a service.
    AlwaysOn,
    /// An agent that answers one step of a workflow run, as the workflow.
    Step,
}

impl SessionKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::AlwaysOn => "always_on",
            Self::Step => "step",
        }
    }

    pub(crate) fn parse(text: &str) -> Self {
        match text {
            "chat" => Self::Chat,
            "step" => Self::Step,
            _ => Self::AlwaysOn,
        }
    }

    pub(crate) const fn lane(self) -> Lane {
        match self {
            Self::Chat => Lane::Chat,
            Self::AlwaysOn | Self::Step => Lane::Background,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NewSession<'a> {
    pub workspace: &'a str,
    pub agent: &'a str,
    /// Which one of the agent's sessions; nothing makes a new one every time.
    pub key: Option<&'a str>,
    pub kind: SessionKind,
    pub owner: &'a str,
    pub title: &'a str,
}

/// A session as a list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRow {
    pub id: String,
    pub agent: String,
    pub key: String,
    pub kind: SessionKind,
    pub owner: String,
    pub title: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

const ROW: &str = "id, agent, key, kind, owner, title, created_ms, updated_ms";

fn session_row(row: &AnyRow) -> Result<SessionRow, DbError> {
    Ok(SessionRow {
        id: row.try_get("id")?,
        agent: row.try_get("agent")?,
        key: row.try_get("key")?,
        kind: SessionKind::parse(&row.try_get::<String, _>("kind")?),
        owner: row.try_get("owner")?,
        title: row.try_get("title")?,
        created_ms: row.try_get("created_ms")?,
        updated_ms: row.try_get("updated_ms")?,
    })
}

#[derive(Clone)]
pub struct Sessions {
    db: Db,
}

/// What a change needs to know of the session it is for.
struct Known {
    kind: SessionKind,
    owner: String,
}

/// A turn of a session.
pub(crate) fn turn<'a>(
    workspace: &'a str,
    session: &'a str,
    lane: Lane,
    due_ms: Option<i64>,
    person: Option<(&'a str, &'a str)>,
) -> NewTask<'a> {
    NewTask {
        workspace,
        kind: Kind::Agent,
        subject: session,
        line: Some(session),
        lane,
        due_ms,
        person,
        pinned: "",
    }
}

/// Adds something to the conversation. Only the server that holds the session's turn does, so no two take the same place.
async fn say(
    tx: &mut AnyConnection,
    session: &str,
    task: &str,
    entry: &Entry,
) -> Result<(), DbError> {
    let m = &entry.message;
    sqlx::query("INSERT INTO messages (id, session_id, seq, role, cause, body, calls, call_id, failed, task_id, created_ms, files, original) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)")
        .bind(&entry.id)
        .bind(session)
        .bind(entry.seq)
        .bind(m.role.as_str())
        .bind(entry.cause.as_str())
        .bind(&m.text)
        .bind(serde_json::to_string(&m.calls)?)
        .bind(m.call_id.as_deref().unwrap_or_default())
        .bind(i64::from(m.failed))
        .bind(task)
        .bind(entry.at_ms)
        .bind(serde_json::to_string(&entry.files)?)
        .bind(m.original.as_ref().map(serde_json::to_string).transpose()?.unwrap_or_default())
        .execute(tx)
        .await?;
    Ok(())
}

fn files(row: &AnyRow) -> Result<Vec<SentFile>, DbError> {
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
const READ: &str = "'' AS original";

/// The calls of a session that are not answered yet, in the order they were asked for.
async fn open(tx: &mut AnyConnection, session: &str) -> Result<Vec<Operation>, DbError> {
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

pub(crate) async fn create(
    db: &Db,
    tx: &mut AnyConnection,
    new: &NewSession<'_>,
) -> Result<String, DbError> {
    let id = new_id();
    let now = db.engine.now();
    Ok(sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO sessions (id, workspace, agent, key, kind, owner, title, pinned, notes, summary, summary_to, unread, created_ms, updated_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, '', '', '', 0, 0, {now}, {now}) \
         ON CONFLICT (workspace, agent, key) DO UPDATE SET updated_ms = sessions.updated_ms RETURNING id"
    )))
    .bind(&id)
    .bind(new.workspace)
    .bind(new.agent)
    .bind(new.key.unwrap_or(&id))
    .bind(new.kind.as_str())
    .bind(new.owner)
    .bind(new.title)
    .fetch_one(tx)
    .await?
    .try_get("id")?)
}

impl Sessions {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    fn tasks(&self) -> Tasks {
        Tasks::new(self.db.clone())
    }

    /// The session with this key, made if there is none yet.
    pub async fn create(&self, new: &NewSession<'_>) -> Result<String, DbError> {
        let mut connection = self.db.pool().acquire().await?;
        create(&self.db, &mut connection, new).await
    }

    /// The workspace's sessions of a kind, the one touched last first; of one owner, or of everybody.
    pub async fn list(
        &self,
        workspace: &str,
        kind: SessionKind,
        owner: Option<&str>,
    ) -> Result<Vec<SessionRow>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {ROW} FROM sessions WHERE workspace = $1 AND kind = $2 AND ($3 = '' OR owner = $3) ORDER BY updated_ms DESC, id"
        )))
        .bind(workspace)
        .bind(kind.as_str())
        .bind(owner.unwrap_or_default())
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(session_row)
        .collect()
    }

    /// Everything that was said after `seq`, in order.
    pub async fn said_after(&self, session: &str, seq: i64) -> Result<Vec<Entry>, DbError> {
        self.entries(session, seq, READ).await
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
    async fn shown(&self, id: &str) -> Result<Conversation, DbError> {
        let row = sqlx::query("SELECT workspace, agent, owner, pinned, notes, summary, summary_to, measured, measured_to FROM sessions WHERE id = $1")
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

async fn known(
    tx: &mut AnyConnection,
    workspace: &str,
    session: &str,
) -> Result<Option<Known>, DbError> {
    sqlx::query("SELECT kind, owner FROM sessions WHERE id = $1 AND workspace = $2")
        .bind(session)
        .bind(workspace)
        .fetch_optional(tx)
        .await?
        .map(|row| {
            Ok(Known {
                kind: SessionKind::parse(&row.try_get::<String, _>("kind")?),
                owner: row.try_get("owner")?,
            })
        })
        .transpose()
}
