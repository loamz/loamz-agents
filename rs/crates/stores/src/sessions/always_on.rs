//! Agents that work by themselves: who may reach them, whether they are switched on, and which version may use its tools.

use loamz_agents_runtime::Lane;
use sqlx::{AssertSqlSafe, Row, any::AnyRow};

use super::{SessionKind, Sessions};
use crate::{DbError, audit, clock::now_ms};

/// Who may write to an always-on agent, read what it says, and ask it something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Owner,     // Its owner and the admins
    Workspace, // Every member
}

impl Audience {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Workspace => "workspace",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "owner" => Some(Self::Owner),
            "workspace" => Some(Self::Workspace),
            _ => None,
        }
    }
}

/// An always-on agent as its settings show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlwaysOn {
    pub id: String,
    pub agent: String,
    pub owner: String,
    pub title: String,
    pub audience: Audience,
    pub paused: bool,
    /// The agent version an admin let use its tools; 0 when none, and then it has only the tools for its own session.
    pub approved_version: i64,
    pub approved_by: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

/// What a change of settings sets; what is `None` stays.
#[derive(Clone, Copy, Debug, Default)]
pub struct AlwaysOnChange<'a> {
    pub title: Option<&'a str>,
    pub audience: Option<Audience>,
    pub paused: Option<bool>,
}

/// While an agent is switched off, its next turn is due at a time that never comes. 2100-01-01.
pub(crate) const PAUSED_DUE_MS: i64 = 4_102_444_800_000;

const COLUMNS: &str = "id, agent, owner, title, audience, paused, approved_version, approved_by, created_ms, updated_ms";

fn always_on(row: &AnyRow) -> Result<AlwaysOn, DbError> {
    Ok(AlwaysOn {
        id: row.try_get("id")?,
        agent: row.try_get("agent")?,
        owner: row.try_get("owner")?,
        title: row.try_get("title")?,
        audience: Audience::parse(&row.try_get::<String, _>("audience")?)
            .unwrap_or(Audience::Owner),
        paused: row.try_get::<i64, _>("paused")? == 1,
        approved_version: row.try_get("approved_version")?,
        approved_by: row.try_get("approved_by")?,
        created_ms: row.try_get("created_ms")?,
        updated_ms: row.try_get("updated_ms")?,
    })
}

impl Sessions {
    /// The workspace's always-on agents, by name. Who may see which is the caller's to decide.
    pub async fn always_on_agents(&self, workspace: &str) -> Result<Vec<AlwaysOn>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM sessions WHERE workspace = $1 AND kind = $2 ORDER BY title, id"
        )))
        .bind(workspace)
        .bind(SessionKind::AlwaysOn.as_str())
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(always_on)
        .collect()
    }

    pub async fn always_on_agent(
        &self,
        workspace: &str,
        id: &str,
    ) -> Result<Option<AlwaysOn>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM sessions WHERE workspace = $1 AND id = $2 AND kind = $3"
        )))
        .bind(workspace)
        .bind(id)
        .bind(SessionKind::AlwaysOn.as_str())
        .fetch_optional(self.db.pool())
        .await?
        .as_ref()
        .map(always_on)
        .transpose()
    }

    /// Changes an always-on agent's settings. Switched off, nothing wakes it and the turn it is in is stopped; what would have woken it
    /// waits. Switched on again, it takes that in. `false` when there is no such agent.
    pub async fn change_always_on(
        &self,
        workspace: &str,
        id: &str,
        change: &AlwaysOnChange<'_>,
        by: &str,
    ) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let now = self.db.engine.now();
        let changed = sqlx::query(AssertSqlSafe(format!(
            "UPDATE sessions SET title = COALESCE($1, title), audience = COALESCE($2, audience), paused = COALESCE($3, paused), updated_ms = {now} \
             WHERE workspace = $4 AND id = $5 AND kind = $6"
        )))
        .bind(change.title)
        .bind(change.audience.map(Audience::as_str))
        .bind(change.paused.map(i64::from))
        .bind(workspace)
        .bind(id)
        .bind(SessionKind::AlwaysOn.as_str())
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 0 {
            return Ok(false);
        }
        match change.paused {
            Some(true) => {
                sqlx::query("UPDATE tasks SET due_ms = $1 WHERE line = $2 AND state = 'queued'")
                    .bind(PAUSED_DUE_MS)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            Some(false) => {
                sqlx::query(AssertSqlSafe(format!(
                    "UPDATE tasks SET due_ms = COALESCE((SELECT MIN(w.due_ms) FROM wakes w WHERE w.session_id = $1 AND w.taken_ms = 0), {now}) \
                     WHERE line = $1 AND state = 'queued'"
                )))
                .bind(id)
                .execute(&mut *tx)
                .await?;
                self.db.ring(&mut tx, Lane::Background).await?;
            }
            None => {}
        }
        audit::record(&mut tx, now_ms(), by, "agent.always_on.change", id, "").await?;
        tx.commit().await?;
        // After the change, not with it: a save holds its task before the workspace.
        if change.paused == Some(true)
            && let Some(running) = self.tasks().current(id).await?
        {
            self.tasks().ask_to_stop(workspace, &running).await?;
        }
        Ok(true)
    }

    /// Lets one version of the agent use its tools, as the workspace's identity; 0 takes that back. `false` when there is no such agent.
    pub async fn approve_tools(
        &self,
        workspace: &str,
        id: &str,
        version: i64,
        by: &str,
    ) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let approver = if version > 0 { by } else { "" };
        let changed = sqlx::query("UPDATE sessions SET approved_version = $1, approved_by = $2 WHERE workspace = $3 AND id = $4 AND kind = $5")
            .bind(version)
            .bind(approver)
            .bind(workspace)
            .bind(id)
            .bind(SessionKind::AlwaysOn.as_str())
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() == 0 {
            return Ok(false);
        }
        let action = if version > 0 {
            "agent.always_on.approve"
        } else {
            "agent.always_on.withdraw"
        };
        audit::record(&mut tx, now_ms(), by, action, id, &version.to_string()).await?;
        tx.commit().await?;
        Ok(true)
    }
}
