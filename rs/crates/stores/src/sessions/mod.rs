//! Agents' sessions in the database: who they are, what wakes them, what a person has to decide, and every step of their turns.

mod always_on;
mod chats;
mod history;
use history::{append_message, files, pending_operations};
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
    /// A conversation of a deployment's customer, in the developer's own app. It works as the deployment, and on the server the customer
    /// talks to, so its text can be streamed to them.
    App,
}

impl SessionKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::AlwaysOn => "always_on",
            Self::Step => "step",
            Self::App => "app",
        }
    }

    /// Whether its turns are worked on where whoever talks to it is: a person, or a deployment's customer.
    #[must_use]
    pub const fn follows_its_owner(self) -> bool {
        matches!(self, Self::Chat | Self::App)
    }

    pub(crate) fn parse(text: &str) -> Self {
        match text {
            "chat" => Self::Chat,
            "step" => Self::Step,
            "app" => Self::App,
            _ => Self::AlwaysOn,
        }
    }

    pub(crate) const fn lane(self) -> Lane {
        match self {
            Self::Chat | Self::App => Lane::Chat,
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
    /// The agent version a person tries out in a conversation; 0 follows the published one.
    pub version: i64,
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
    /// The agent version tried out; 0 follows the published one.
    pub version: i64,
    pub created_ms: i64,
    pub updated_ms: i64,
}

const ROW: &str = "id, agent, key, kind, owner, title, version, created_ms, updated_ms";

fn session_row(row: &AnyRow) -> Result<SessionRow, DbError> {
    Ok(SessionRow {
        id: row.try_get("id")?,
        agent: row.try_get("agent")?,
        key: row.try_get("key")?,
        kind: SessionKind::parse(&row.try_get::<String, _>("kind")?),
        owner: row.try_get("owner")?,
        title: row.try_get("title")?,
        version: row.try_get("version")?,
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

pub(crate) async fn create(
    db: &Db,
    tx: &mut AnyConnection,
    new: &NewSession<'_>,
) -> Result<String, DbError> {
    let id = new_id();
    let now = db.engine.now();
    Ok(sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO sessions (id, workspace, agent, key, kind, owner, title, version, pinned, notes, summary, summary_to, unread, created_ms, updated_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, '', '', '', 0, 0, {now}, {now}) \
         ON CONFLICT (workspace, agent, key) DO UPDATE SET updated_ms = sessions.updated_ms RETURNING id"
    )))
    .bind(&id)
    .bind(new.workspace)
    .bind(new.agent)
    .bind(new.key.unwrap_or(&id))
    .bind(new.kind.as_str())
    .bind(new.owner)
    .bind(new.title)
    .bind(new.version)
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

    /// A person's conversations, the one touched last first: those that try out a version of an agent, or the others.
    pub async fn chats(
        &self,
        workspace: &str,
        owner: &str,
        which: &ChatFilter<'_>,
    ) -> Result<Vec<SessionRow>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {ROW} FROM sessions WHERE workspace = $1 AND kind = $2 AND owner = $3 AND ($4 = '' OR agent = $4) \
             AND (($5 = 1 AND version > 0) OR ($5 = 0 AND version = 0)) ORDER BY updated_ms DESC, id"
        )))
        .bind(workspace)
        .bind(SessionKind::Chat.as_str())
        .bind(owner)
        .bind(which.agent.unwrap_or_default())
        .bind(i64::from(which.testing))
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(session_row)
        .collect()
    }
}

/// Which of a person's conversations to list.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChatFilter<'a> {
    /// Only those with this agent.
    pub agent: Option<&'a str>,
    /// Those that try out a version, instead of the others.
    pub testing: bool,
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
