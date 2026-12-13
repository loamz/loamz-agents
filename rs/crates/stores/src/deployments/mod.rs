//! Deployments: a version of an agent put in front of a developer's own customers. What an admin approved for each, whether it is on, its
//! limits and its keys. A deployment belongs to the workspace; who may change what is the server's to decide.

mod conversations;
mod keys;
mod usage;

pub use conversations::{CustomerErasure, OWNER_PREFIX, customer, deployment_of};
pub use keys::{DeploymentKey, KeyAdded, NewKey};
pub(crate) use usage::count;
pub use usage::{DayUsage, DeploymentUsage};

use serde::{Deserialize, Serialize};
use sqlx::{AnyConnection, AssertSqlSafe, Row, any::AnyRow};

use crate::{ConnectionParts, Db, DbError, audit, clock::new_id, clock::now_ms};

/// What an admin let a deployment use: one version of its agent, and of that version only what is named here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub version: i64,
    pub tools: Vec<String>,
    /// Tools that run without asking the customer first.
    pub no_ask: Vec<String>,
    pub knowledge: Vec<String>,
    pub skills: Vec<String>,
    pub connections: ConnectionParts,
}

/// Why a deployment is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffReason {
    SwitchedOff,
    AccessWithdrawn,
    AgentDeleted,
}

impl OffReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SwitchedOff => "switched_off",
            Self::AccessWithdrawn => "access_withdrawn",
            Self::AgentDeleted => "agent_deleted",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "switched_off" => Some(Self::SwitchedOff),
            "access_withdrawn" => Some(Self::AccessWithdrawn),
            "agent_deleted" => Some(Self::AgentDeleted),
            _ => None,
        }
    }
}

/// The limits of a deployment of its own; `None` is no limit. The workspace's budget applies as well.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub tokens_per_day: Option<i64>,
    pub messages_per_user_per_hour: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deployment {
    pub id: String,
    pub workspace: String,
    pub agent: String,
    pub name: String,
    pub on: bool,
    pub off_reason: Option<OffReason>,
    /// `None` until an admin approves it.
    pub access: Option<Access>,
    pub approved_by: String,
    pub approved_ms: i64,
    pub limits: Limits,
    pub made_by: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

/// How switching a deployment on went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchOn {
    Done,
    NotFound,
    /// Nothing is approved for it yet.
    NeedsAccess,
}

const COLUMNS: &str = "id, workspace, agent, name, enabled, off_reason, access, approved_by, approved_ms, tokens_per_day, \
     messages_per_user_per_hour, made_by, created_ms, updated_ms";
/// The same, where another table is joined.
const QUALIFIED: &str = "d.id, d.workspace, d.agent, d.name, d.enabled, d.off_reason, d.access, d.approved_by, d.approved_ms, \
     d.tokens_per_day, d.messages_per_user_per_hour, d.made_by, d.created_ms, d.updated_ms";

fn limit(tokens: i64) -> Option<i64> {
    (tokens > 0).then_some(tokens)
}

fn deployment(row: &AnyRow) -> Result<Deployment, DbError> {
    let access: String = row.try_get("access")?;
    Ok(Deployment {
        id: row.try_get("id")?,
        workspace: row.try_get("workspace")?,
        agent: row.try_get("agent")?,
        name: row.try_get("name")?,
        on: row.try_get::<i64, _>("enabled")? == 1,
        off_reason: OffReason::parse(&row.try_get::<String, _>("off_reason")?),
        // An access that cannot be read is none: nothing runs on the strength of a record nobody can understand.
        access: serde_json::from_str(&access).ok(),
        approved_by: row.try_get("approved_by")?,
        approved_ms: row.try_get("approved_ms")?,
        limits: Limits {
            tokens_per_day: limit(row.try_get("tokens_per_day")?),
            messages_per_user_per_hour: limit(row.try_get("messages_per_user_per_hour")?),
        },
        made_by: row.try_get("made_by")?,
        created_ms: row.try_get("created_ms")?,
        updated_ms: row.try_get("updated_ms")?,
    })
}

#[derive(Clone)]
pub struct Deployments {
    db: Db,
}

impl Deployments {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// A new deployment: off, with nothing approved and no keys.
    pub async fn create(
        &self,
        workspace: &str,
        agent: &str,
        name: &str,
        by: &str,
    ) -> Result<Deployment, DbError> {
        let (id, now) = (format!("dep_{}", new_id().replace('-', "")), now_ms());
        let mut tx = self.db.change(workspace).await?;
        sqlx::query("INSERT INTO deployments (id, workspace, agent, name, enabled, off_reason, access, version, approved_by, approved_ms, tokens_per_day, messages_per_user_per_hour, made_by, created_ms, updated_ms) \
             VALUES ($1, $2, $3, $4, 0, '', '', 0, '', 0, 0, 0, $5, $6, $6)")
            .bind(&id)
            .bind(workspace)
            .bind(agent)
            .bind(name)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now, by, "deployment.create", &id, name).await?;
        tx.commit().await?;
        self.get(workspace, &id)
            .await?
            .ok_or(DbError::Sqlx(sqlx::Error::RowNotFound))
    }

    /// The workspace's deployments, the newest first. Who may see which is the caller's to decide.
    pub async fn list(&self, workspace: &str) -> Result<Vec<Deployment>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM deployments WHERE workspace = $1 ORDER BY created_ms DESC, id"
        )))
        .bind(workspace)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(deployment)
        .collect()
    }

    pub async fn get(&self, workspace: &str, id: &str) -> Result<Option<Deployment>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM deployments WHERE workspace = $1 AND id = $2"
        )))
        .bind(workspace)
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?
        .as_ref()
        .map(deployment)
        .transpose()
    }

    /// The deployment, whatever workspace it is in: for its customers, who name it alone.
    pub async fn find(&self, id: &str) -> Result<Option<Deployment>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM deployments WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?
        .as_ref()
        .map(deployment)
        .transpose()
    }

    /// `false` when there is no such deployment.
    pub async fn rename(
        &self,
        workspace: &str,
        id: &str,
        name: &str,
        by: &str,
    ) -> Result<bool, DbError> {
        let set = "name = $3";
        self.change(workspace, id, set, name, ("deployment.rename", name), by)
            .await
    }

    pub async fn switch_on(
        &self,
        workspace: &str,
        id: &str,
        by: &str,
    ) -> Result<SwitchOn, DbError> {
        let Some(found) = self.get(workspace, id).await? else {
            return Ok(SwitchOn::NotFound);
        };
        if found.access.is_none() {
            return Ok(SwitchOn::NeedsAccess);
        }
        let set = "enabled = 1, off_reason = $3";
        let switched = self
            .change(workspace, id, set, "", ("deployment.on", ""), by)
            .await?;
        Ok(if switched {
            SwitchOn::Done
        } else {
            SwitchOn::NotFound
        })
    }

    /// Switches it off: what its customers asked waits no more, and answers under way stop. Conversations are kept.
    pub async fn switch_off(
        &self,
        workspace: &str,
        id: &str,
        why: OffReason,
        by: &str,
    ) -> Result<bool, DbError> {
        let set = "enabled = 0, off_reason = $3";
        let action = ("deployment.off", why.as_str());
        let switched = self
            .change(workspace, id, set, why.as_str(), action, by)
            .await?;
        if switched {
            conversations::stop_all(&self.db, id).await?;
        }
        Ok(switched)
    }

    /// Approves what it may use, and so which version runs. Answers under way finish on the version they started with.
    pub async fn approve(
        &self,
        workspace: &str,
        id: &str,
        access: &Access,
        by: &str,
    ) -> Result<bool, DbError> {
        let now = now_ms();
        let json = serde_json::to_string(access)?;
        let mut tx = self.db.change(workspace).await?;
        let changed = sqlx::query("UPDATE deployments SET access = $1, version = $2, approved_by = $3, approved_ms = $4, updated_ms = $4 WHERE workspace = $5 AND id = $6")
            .bind(&json)
            .bind(access.version)
            .bind(by)
            .bind(now)
            .bind(workspace)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() == 0 {
            return Ok(false);
        }
        audit::record(&mut tx, now, by, "deployment.approve", id, &json).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Takes what was approved back. It switches off, as for [`Self::switch_off`].
    pub async fn withdraw(&self, workspace: &str, id: &str, by: &str) -> Result<bool, DbError> {
        let set = "access = '', version = 0, approved_by = '', approved_ms = 0, enabled = 0, off_reason = $3";
        let why = OffReason::AccessWithdrawn.as_str();
        let withdrawn = self
            .change(workspace, id, set, why, ("deployment.withdraw", ""), by)
            .await?;
        if withdrawn {
            conversations::stop_all(&self.db, id).await?;
        }
        Ok(withdrawn)
    }

    pub async fn set_limits(
        &self,
        workspace: &str,
        id: &str,
        limits: Limits,
        by: &str,
    ) -> Result<bool, DbError> {
        let now = now_ms();
        let (tokens, messages) = (
            limits.tokens_per_day.unwrap_or_default(),
            limits.messages_per_user_per_hour.unwrap_or_default(),
        );
        let mut tx = self.db.change(workspace).await?;
        let changed = sqlx::query("UPDATE deployments SET tokens_per_day = $1, messages_per_user_per_hour = $2, updated_ms = $3 WHERE workspace = $4 AND id = $5")
            .bind(tokens)
            .bind(messages)
            .bind(now)
            .bind(workspace)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() == 0 {
            return Ok(false);
        }
        let detail = format!("tokens a day {tokens}, messages per user an hour {messages}");
        audit::record(&mut tx, now, by, "deployment.limits", id, &detail).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// One audited change of a deployment's own row. `set` may use `$3`, which is `value`.
    async fn change(
        &self,
        workspace: &str,
        id: &str,
        set: &str,
        value: &str,
        (action, detail): (&str, &str),
        by: &str,
    ) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let changed = sqlx::query(AssertSqlSafe(format!(
            "UPDATE deployments SET {set}, updated_ms = {now} WHERE workspace = $1 AND id = $2"
        )))
        .bind(workspace)
        .bind(id)
        .bind(value)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 0 {
            return Ok(false);
        }
        audit::record(&mut tx, now, by, action, id, detail).await?;
        tx.commit().await?;
        Ok(true)
    }
}

/// SHA-256 of `text`, in hex: how keys are kept, and how a customer's thread is named.
fn sha256_hex(text: &str) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// An agent that is deleted takes its deployments off with it, in the same change.
pub(crate) async fn agent_deleted(
    tx: &mut AnyConnection,
    agent: &str,
) -> Result<Vec<String>, DbError> {
    let now = now_ms();
    let rows = sqlx::query("UPDATE deployments SET enabled = 0, off_reason = $1, updated_ms = $2 WHERE agent = $3 RETURNING id")
        .bind(OffReason::AgentDeleted.as_str())
        .bind(now)
        .bind(agent)
        .fetch_all(tx)
        .await?;
    rows.iter().map(|row| Ok(row.try_get("id")?)).collect()
}

/// Stops what the deployments' customers asked, after the change that took them off is saved.
pub(crate) async fn stop_deployments(db: &Db, ids: &[String]) -> Result<(), DbError> {
    for id in ids {
        conversations::stop_all(db, id).await?;
    }
    Ok(())
}
