//! What wakes an agent. Whoever sends something adds a wake-up and makes sure that the session has a turn in time, in one transaction.
//! The turn takes it into the conversation. The same wake-up counts once, however often it is sent.

use loamz_agents_kernel::{Cause, Entry, Message, Role, SentFile};
use loamz_agents_runtime::Lane;
use sqlx::{AnyConnection, AssertSqlSafe, Row};

use super::{SessionKind, Sessions, files, known, say, triggers, turn};
use crate::{
    DbError,
    clock::new_id,
    db::Engine,
    tasks::{Held, queue},
};

/// The most that may wait in one session; whoever sends more is told that it is full.
pub const MAX_WAITING: i64 = 1000;
/// The most turns that may be queued in a workspace before events are refused.
const MAX_QUEUED: i64 = 10_000;
/// What one turn takes in at once.
const TAKE: i64 = 50;
const TAKE_BYTES: usize = 64 * 1024;
const TITLE: usize = 60;

/// Something a person writes.
#[derive(Clone, Copy, Debug)]
pub struct NewMessage<'a> {
    /// The sender's own id for it, so sending it again is harmless.
    pub id: &'a str,
    pub text: &'a str,
    pub files: &'a [SentFile],
}

/// What became of something sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    /// Its id here, which it keeps in the conversation.
    Accepted(String),
    /// It was sent before, and has this id.
    Already(String),
    /// Too much is waiting.
    Full,
    /// There is none, or it is another person's conversation.
    NoSession,
}

/// A reason to wake up.
pub(super) struct Wake<'a> {
    pub session: &'a str,
    pub origin: &'a str,
    pub cause: Cause,
    pub trigger: &'a str,
    pub event: &'a str,
    pub body: &'a str,
    pub files: &'a [SentFile],
    /// By the database's clock; nothing for now.
    pub due_ms: Option<i64>,
}

/// Adds a wake-up and gives its id, unless it is there already.
pub(super) async fn put(
    engine: Engine,
    tx: &mut AnyConnection,
    wake: &Wake<'_>,
) -> Result<Option<String>, DbError> {
    let (id, now) = (new_id(), engine.now());
    let added = sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO wakes (id, session_id, origin, cause, trigger_id, event_id, body, files, due_ms, taken_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, COALESCE($9, {now}), 0) ON CONFLICT (session_id, origin) DO NOTHING"
    )))
    .bind(&id)
    .bind(wake.session)
    .bind(wake.origin)
    .bind(wake.cause.as_str())
    .bind(wake.trigger)
    .bind(wake.event)
    .bind(wake.body)
    .bind(serde_json::to_string(wake.files)?)
    .bind(wake.due_ms)
    .execute(tx)
    .await?;
    Ok((added.rows_affected() > 0).then_some(id))
}

/// Takes what is due into the conversation, after the place `seq`.
pub(super) async fn take(
    engine: Engine,
    tx: &mut AnyConnection,
    held: &Held,
    task: &str,
    mut seq: i64,
) -> Result<Vec<Entry>, DbError> {
    let rows = sqlx::query("SELECT w.id, w.cause, w.trigger_id, w.body, w.files, COALESCE(e.topic, '') AS topic, COALESCE(e.body, '') AS event FROM wakes w LEFT JOIN events e ON e.id = w.event_id WHERE w.session_id = $1 AND w.taken_ms = 0 AND w.due_ms <= $2 ORDER BY w.due_ms, w.id LIMIT $3")
        .bind(&held.subject)
        .bind(held.now_ms)
        .bind(TAKE)
        .fetch_all(&mut *tx)
        .await?;
    let (mut taken, mut bytes) = (Vec::new(), 0);
    for row in &rows {
        let cause = Cause::parse(&row.try_get::<String, _>("cause")?).unwrap_or(Cause::Event);
        let body: String = row.try_get("body")?;
        let text = match cause {
            Cause::Event => format!(
                "{}\n{}",
                row.try_get::<String, _>("topic")?,
                row.try_get::<String, _>("event")?
            ),
            _ => body.clone(),
        };
        bytes += text.len();
        if bytes > TAKE_BYTES && !taken.is_empty() {
            break;
        }
        seq += 1;
        let entry = Entry {
            id: row.try_get("id")?,
            seq,
            cause,
            at_ms: held.now_ms,
            message: Message::new(Role::User, text),
            files: files(row)?,
        };
        say(&mut *tx, &held.subject, task, &entry).await?;
        sqlx::query("UPDATE wakes SET taken_ms = $1 WHERE id = $2")
            .bind(held.now_ms)
            .bind(&entry.id)
            .execute(&mut *tx)
            .await?;
        if cause == Cause::Schedule {
            triggers::again(
                engine,
                &mut *tx,
                held,
                &row.try_get::<String, _>("trigger_id")?,
            )
            .await?;
        }
        taken.push(entry);
    }
    Ok(taken)
}

impl Sessions {
    /// Writes to a session. `person` is who writes and which server has their sign-in, for a session that works with it.
    pub async fn send(
        &self,
        workspace: &str,
        session: &str,
        message: &NewMessage<'_>,
        person: Option<(&str, &str)>,
    ) -> Result<Sent, DbError> {
        let mut tx = self.db.pool().begin().await?;
        let Some(found) = known(&mut tx, workspace, session).await? else {
            return Ok(Sent::NoSession);
        };
        let theirs = person.is_some_and(|(who, _)| who == found.owner);
        if found.kind == SessionKind::Chat && !theirs {
            return Ok(Sent::NoSession);
        }
        let waiting: i64 =
            sqlx::query("SELECT COUNT(*) AS n FROM wakes WHERE session_id = $1 AND taken_ms = 0")
                .bind(session)
                .fetch_one(&mut *tx)
                .await?
                .try_get("n")?;
        if waiting >= MAX_WAITING {
            return Ok(Sent::Full);
        }
        let wake = Wake {
            session,
            origin: &format!("message/{}", message.id),
            cause: Cause::Message,
            trigger: "",
            event: "",
            body: message.text,
            files: message.files,
            due_ms: None,
        };
        let Some(id) = put(self.db.engine, &mut tx, &wake).await? else {
            let row = sqlx::query("SELECT id FROM wakes WHERE session_id = $1 AND origin = $2")
                .bind(session)
                .bind(wake.origin)
                .fetch_one(&mut *tx)
                .await?;
            return Ok(Sent::Already(row.try_get("id")?));
        };
        // A conversation is called by what was first said in it.
        let first = match (message.text.trim(), message.files) {
            ("", [file, ..]) => &file.path,
            (text, _) => text,
        };
        let now = self.db.engine.now();
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE sessions SET title = CASE WHEN title = '' THEN $1 ELSE title END, updated_ms = {now} WHERE id = $2"
        )))
        .bind(first.chars().take(TITLE).collect::<String>())
        .bind(session)
        .execute(&mut *tx)
        .await?;
        // An agent that works by itself does not borrow the sign-in of whoever writes to it.
        let person = person.filter(|_| found.kind == SessionKind::Chat);
        let turn = turn(workspace, session, found.kind.lane(), None, person);
        queue(&self.db, &mut tx, &turn).await?;
        tx.commit().await?;
        Ok(Sent::Accepted(id))
    }

    /// Something happened: wakes every session that listens to the topic. `event` is the publisher's own id for it.
    pub async fn publish(
        &self,
        workspace: &str,
        topic: &str,
        event: &str,
        body: &str,
    ) -> Result<Sent, DbError> {
        let mut tx = self.db.pool().begin().await?;
        let queued: i64 = sqlx::query("SELECT COUNT(*) AS n FROM (SELECT 1 AS one FROM tasks WHERE state = 'queued' AND lane = $1 AND workspace = $2 LIMIT $3) AS q")
            .bind(Lane::Background.as_str())
            .bind(workspace)
            .bind(MAX_QUEUED)
            .fetch_one(&mut *tx)
            .await?
            .try_get("n")?;
        if queued >= MAX_QUEUED {
            return Ok(Sent::Full);
        }
        let id = new_id();
        let now = self.db.engine.now();
        let added = sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO events (id, workspace, topic, origin, body, created_ms) VALUES ($1, $2, $3, $4, $5, {now}) ON CONFLICT (workspace, topic, origin) DO NOTHING"
        )))
        .bind(&id)
        .bind(workspace)
        .bind(topic)
        .bind(event)
        .bind(body)
        .execute(&mut *tx)
        .await?;
        if added.rows_affected() == 0 {
            let row = sqlx::query(
                "SELECT id FROM events WHERE workspace = $1 AND topic = $2 AND origin = $3",
            )
            .bind(workspace)
            .bind(topic)
            .bind(event)
            .fetch_one(&mut *tx)
            .await?;
            return Ok(Sent::Already(row.try_get("id")?));
        }
        // Always in the same order, so that two events at once do not wait for each other.
        let listening = sqlx::query("SELECT DISTINCT t.session_id, (SELECT COUNT(*) FROM wakes w WHERE w.session_id = t.session_id AND w.taken_ms = 0) AS waiting FROM triggers t WHERE t.workspace = $1 AND t.topic = $2 ORDER BY t.session_id")
            .bind(workspace)
            .bind(topic)
            .fetch_all(&mut *tx)
            .await?;
        let origin = format!("event/{id}");
        for row in &listening {
            let session: String = row.try_get("session_id")?;
            // Nothing is sent to anybody then, so the publisher can send the same event again later.
            if row.try_get::<i64, _>("waiting")? >= MAX_WAITING {
                return Ok(Sent::Full);
            }
            let wake = Wake {
                session: &session,
                origin: &origin,
                cause: Cause::Event,
                trigger: "",
                event: &id,
                body: "",
                files: &[],
                due_ms: None,
            };
            put(self.db.engine, &mut tx, &wake).await?;
            let turn = turn(workspace, &session, Lane::Background, None, None);
            queue(&self.db, &mut tx, &turn).await?;
        }
        tx.commit().await?;
        Ok(Sent::Accepted(id))
    }
}
