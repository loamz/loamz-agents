//! Agents that ask each other. A request is a wake-up of the asked session that says who asked; when the turn that took it in ends, its
//! last answer goes back to the asker as a wake-up of its own. Both are written under the workspace lock, so two agents that ask each
//! other at the same moment lock in the same order.

use loamz_agents_kernel::{AgentRequest, Cause};
use loamz_agents_runtime::State;
use sqlx::{AnyConnection, AssertSqlSafe, Row};

use super::{SessionKind, Sessions, turn};
use crate::{
    Db, DbError,
    clock::new_id,
    tasks::{Held, queue},
};

/// How many requests deep one question may lead: an agent asked by an agent asked by an agent may not ask again.
pub const MAX_REQUEST_DEPTH: i64 = 3;

/// How many requests deep the session's current work is: the deepest request it is answering, or 0.
async fn request_depth_in(tx: &mut AnyConnection, session: &str) -> Result<i64, DbError> {
    Ok(sqlx::query("SELECT COALESCE(MAX(hops), 0) AS hops FROM wakes WHERE session_id = $1 AND sender <> '' AND taken_ms > 0 AND answered_ms = 0")
        .bind(session)
        .fetch_one(tx)
        .await?
        .try_get("hops")?)
}

/// What a session is called when it asks or answers.
async fn display_name(tx: &mut AnyConnection, session: &str) -> Result<String, DbError> {
    let row = sqlx::query("SELECT s.title, s.kind, COALESCE(a.name, '') AS agent FROM sessions s LEFT JOIN agents a ON a.id = s.agent WHERE s.id = $1")
        .bind(session)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        return Ok("an agent".to_owned());
    };
    let (title, agent): (String, String) = (row.try_get("title")?, row.try_get("agent")?);
    let kind = SessionKind::parse(&row.try_get::<String, _>("kind")?);
    Ok(match (kind, title.is_empty(), agent.is_empty()) {
        (SessionKind::AlwaysOn, false, _) => title,
        (_, _, false) => agent,
        _ => "an assistant".to_owned(),
    })
}

/// Adds a wake-up that came from another session.
async fn insert_wake_from_session(
    db: &Db,
    tx: &mut AnyConnection,
    (session, origin, cause): (&str, &str, Cause),
    (sender, hops, body): (&str, i64, &str),
) -> Result<(), DbError> {
    let now = db.engine.now();
    sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO wakes (id, session_id, origin, cause, trigger_id, event_id, body, files, due_ms, taken_ms, sender, hops) \
         VALUES ($1, $2, $3, $4, '', '', $5, '[]', {now}, 0, $6, $7) ON CONFLICT (session_id, origin) DO NOTHING"
    )))
    .bind(new_id())
    .bind(session)
    .bind(origin)
    .bind(cause.as_str())
    .bind(body)
    .bind(sender)
    .bind(hops)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Gives a session a turn now. A person's conversation works with their sign-in, at the server that had it last.
async fn queue_turn(
    db: &Db,
    tx: &mut AnyConnection,
    workspace: &str,
    session: &str,
) -> Result<(), DbError> {
    let kind: String = sqlx::query("SELECT kind FROM sessions WHERE id = $1")
        .bind(session)
        .fetch_one(&mut *tx)
        .await?
        .try_get("kind")?;
    let kind = SessionKind::parse(&kind);
    let person = if kind == SessionKind::Chat {
        sqlx::query("SELECT person, bound FROM tasks WHERE line = $1 AND person <> '' ORDER BY created_ms DESC LIMIT 1")
            .bind(session)
            .fetch_optional(&mut *tx)
            .await?
            .map(|row| Ok::<_, DbError>((row.try_get::<String, _>("person")?, row.try_get::<String, _>("bound")?)))
            .transpose()?
    } else {
        None
    };
    let person = person.as_ref().map(|(who, at)| (who.as_str(), at.as_str()));
    queue(db, tx, &turn(workspace, session, kind.lane(), None, person)).await?;
    Ok(())
}

/// Sends what a tool asked another agent, with the answer it was saved with.
pub(super) async fn send_request(
    db: &Db,
    tx: &mut AnyConnection,
    held: &Held,
    operation: &str,
    request: &AgentRequest,
) -> Result<(), DbError> {
    let target =
        sqlx::query("SELECT id FROM sessions WHERE id = $1 AND workspace = $2 AND kind = $3")
            .bind(&request.session)
            .bind(&held.workspace)
            .bind(SessionKind::AlwaysOn.as_str())
            .fetch_optional(&mut *tx)
            .await?;
    if target.is_none() {
        let no_answer = "The agent you asked does not exist any more: nobody will answer.";
        let reply = (
            held.subject.as_str(),
            &*format!("reply/{operation}"),
            Cause::Reply,
        );
        return insert_wake_from_session(db, tx, reply, ("", 0, no_answer)).await;
    }
    let hops = request_depth_in(tx, &held.subject).await? + 1;
    let body = format!(
        "From {}:\n{}",
        display_name(tx, &held.subject).await?,
        request.text
    );
    let request_wake = (
        request.session.as_str(),
        &*format!("request/{operation}"),
        Cause::Request,
    );
    insert_wake_from_session(db, tx, request_wake, (&held.subject, hops, &body)).await?;
    queue_turn(db, tx, &held.workspace, &request.session).await
}

/// The turn has ended: every request it took in gets its answer, the last thing the agent said, or why it could not answer. A turn
/// that waits for a person answers when it ends.
pub(super) async fn reply_to_requests(
    db: &Db,
    tx: &mut AnyConnection,
    held: &Held,
    (state, reason): (State, &str),
) -> Result<(), DbError> {
    if state == State::Waiting {
        return Ok(());
    }
    let pending_requests = sqlx::query("SELECT id, sender FROM wakes WHERE session_id = $1 AND sender <> '' AND taken_ms > 0 AND answered_ms = 0 ORDER BY id")
        .bind(&held.subject)
        .fetch_all(&mut *tx)
        .await?;
    if pending_requests.is_empty() {
        return Ok(());
    }
    let last_response = sqlx::query("SELECT body FROM messages WHERE session_id = $1 AND role = 'assistant' AND body <> '' ORDER BY seq DESC LIMIT 1")
        .bind(&held.subject)
        .fetch_optional(&mut *tx)
        .await?
        .map(|row| row.try_get::<String, _>("body"))
        .transpose()?;
    let name = display_name(tx, &held.subject).await?;
    let body = match (state, last_response) {
        (State::Done, Some(response)) => format!("{name} answers:\n{response}"),
        (State::Done, None) => format!("{name} did not say anything."),
        _ => format!("{name} could not answer: {reason}"),
    };
    for row in &pending_requests {
        let (id, sender): (String, String) = (row.try_get("id")?, row.try_get("sender")?);
        sqlx::query("UPDATE wakes SET answered_ms = $1 WHERE id = $2")
            .bind(held.now_ms)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        let asker_deleted = sqlx::query("SELECT id FROM sessions WHERE id = $1")
            .bind(&sender)
            .fetch_optional(&mut *tx)
            .await?
            .is_none();
        if asker_deleted {
            continue;
        }
        insert_wake_from_session(
            db,
            tx,
            (&sender, &format!("reply/{id}"), Cause::Reply),
            ("", 0, &body),
        )
        .await?;
        queue_turn(db, tx, &held.workspace, &sender).await?;
    }
    Ok(())
}

impl Sessions {
    /// How many requests deep the session's current work is. An agent at [`MAX_REQUEST_DEPTH`] may not ask another.
    pub async fn request_depth(&self, session: &str) -> Result<i64, DbError> {
        let mut connection = self.db.pool().acquire().await?;
        request_depth_in(&mut connection, session).await
    }
}
