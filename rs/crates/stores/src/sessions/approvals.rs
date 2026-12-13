//! What a person has to decide. Deciding changes the call itself, exactly the one that was asked about, and gives the session a turn.

use loamz_agents_kernel::{Operation, Standing};
use serde_json::Value;
use sqlx::{AnyConnection, Row};

use super::{SessionKind, Sessions, known, turn};
use crate::{
    DbError, audit,
    clock::{new_id, now_ms},
    tasks::queue,
};

/// A question that waits for an answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Waits {
    pub id: String,
    pub session: String,
    /// The agent that asks.
    pub agent: String,
    /// In a conversation only its owner can decide.
    pub kind: SessionKind,
    pub owner: String,
    pub question: String,
    pub tool: String,
    pub arguments: Value,
    pub created_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Taken,
    /// Somebody decided before.
    Already,
    /// There is none, or it is another person's conversation.
    NotFound,
}

/// Asks about a call that now stands as one that waits.
pub(super) async fn ask(
    tx: &mut AnyConnection,
    workspace: &str,
    operation: &Operation,
    now: i64,
) -> Result<(), DbError> {
    let tool = &operation.call.name;
    let question = if operation.standing == Standing::Unsure {
        format!("It is not known whether {tool} happened. Run it again?")
    } else {
        format!("Run {tool}?")
    };
    sqlx::query("INSERT INTO approvals (id, workspace, operation_id, question, state, decided_by, created_ms, decided_ms) VALUES ($1, $2, $3, $4, 'waiting', '', $5, 0)")
        .bind(new_id())
        .bind(workspace)
        .bind(&operation.id)
        .bind(question)
        .bind(now)
        .execute(tx)
        .await?;
    Ok(())
}

impl Sessions {
    /// Every question that waits in the workspace, or in one session of it, the oldest first.
    pub async fn waiting(
        &self,
        workspace: &str,
        session: Option<&str>,
    ) -> Result<Vec<Waits>, DbError> {
        sqlx::query("SELECT a.id, a.question, a.created_ms, o.session_id, o.tool, o.arguments, s.agent, s.kind, s.owner FROM approvals a JOIN operations o ON o.id = a.operation_id JOIN sessions s ON s.id = o.session_id WHERE a.workspace = $1 AND a.state = 'waiting' AND ($2 = '' OR o.session_id = $2) ORDER BY a.created_ms, a.id")
            .bind(workspace)
            .bind(session.unwrap_or_default())
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|row| {
                Ok(Waits {
                    id: row.try_get("id")?,
                    session: row.try_get("session_id")?,
                    agent: row.try_get("agent")?,
                    kind: SessionKind::parse(&row.try_get::<String, _>("kind")?),
                    owner: row.try_get("owner")?,
                    question: row.try_get("question")?,
                    tool: row.try_get("tool")?,
                    arguments: serde_json::from_str(&row.try_get::<String, _>("arguments")?)?,
                    created_ms: row.try_get("created_ms")?,
                })
            })
            .collect()
    }

    /// The conversation of this person in which a question was asked.
    pub async fn asks_in(
        &self,
        workspace: &str,
        owner: &str,
        approval: &str,
    ) -> Result<Option<String>, DbError> {
        sqlx::query("SELECT s.id FROM approvals a JOIN operations o ON o.id = a.operation_id JOIN sessions s ON s.id = o.session_id WHERE a.id = $1 AND a.workspace = $2 AND s.owner = $3 AND s.kind = $4")
            .bind(approval)
            .bind(workspace)
            .bind(owner)
            .bind(SessionKind::Chat.as_str())
            .fetch_optional(self.db.pool())
            .await?
            .map(|row| Ok(row.try_get("id")?))
            .transpose()
    }

    /// Decides, once. Whether `by` may decide for an agent that works by itself is the caller's to check. `server` has the sign-in of
    /// whoever decides, for a session that goes on with it.
    pub async fn decide(
        &self,
        workspace: &str,
        approval: &str,
        by: &str,
        yes: bool,
        server: &str,
    ) -> Result<Decision, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let Some(row) = sqlx::query("SELECT a.state, a.operation_id, o.session_id FROM approvals a JOIN operations o ON o.id = a.operation_id WHERE a.id = $1 AND a.workspace = $2")
            .bind(approval)
            .bind(workspace)
            .fetch_optional(&mut *tx)
            .await?
        else {
            return Ok(Decision::NotFound);
        };
        let session: String = row.try_get("session_id")?;
        let Some(found) = known(&mut tx, workspace, &session).await? else {
            return Ok(Decision::NotFound);
        };
        let chat = found.kind == SessionKind::Chat;
        if chat && found.owner != by {
            return Ok(Decision::NotFound);
        }
        if row.try_get::<String, _>("state")? != "waiting" {
            return Ok(Decision::Already);
        }
        let standing = if yes {
            Standing::Approved
        } else {
            Standing::Refused
        };
        let now = now_ms();
        sqlx::query(
            "UPDATE approvals SET state = $1, decided_by = $2, decided_ms = $3 WHERE id = $4",
        )
        .bind(standing.as_str())
        .bind(by)
        .bind(now)
        .bind(approval)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE operations SET standing = $1, updated_ms = $2 WHERE id = $3 AND standing IN ('approval', 'unsure')")
            .bind(standing.as_str())
            .bind(now)
            .bind(row.try_get::<String, _>("operation_id")?)
            .execute(&mut *tx)
            .await?;
        let person = chat.then_some((by, server));
        let turn = turn(workspace, &session, found.kind.lane(), None, person);
        queue(&self.db, &mut tx, &turn).await?;
        let action = if yes {
            "operation.approve"
        } else {
            "operation.refuse"
        };
        let detail = format!("agent {}, session {session}", found.agent);
        audit::record(&mut tx, now, by, action, approval, &detail).await?;
        tx.commit().await?;
        Ok(Decision::Taken)
    }
}
