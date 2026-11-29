//! Where the identity of a workspace's workflows is kept (the token itself is in the vault, never here), and which workflow versions an
//! admin has approved to read as it.

use std::collections::BTreeMap;

use sqlx::Row;

use crate::{Db, DbError, audit, clock::now_ms};

#[derive(Clone)]
pub struct Identities {
    db: Db,
}

impl Identities {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// The vault reference of the workspace's workflow identity, if it has one.
    pub async fn get(&self, workspace: &str) -> Result<Option<String>, DbError> {
        sqlx::query("SELECT secret_ref FROM workflow_identities WHERE workspace = $1")
            .bind(workspace)
            .fetch_optional(self.db.pool())
            .await?
            .map(|r| r.try_get("secret_ref").map_err(DbError::from))
            .transpose()
    }

    /// Records where the identity is kept (replacing any earlier), with its audit entry.
    pub async fn set(&self, workspace: &str, secret_ref: &str, by: &str) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("DELETE FROM workflow_identities WHERE workspace = $1")
            .bind(workspace)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO workflow_identities (workspace, secret_ref, set_by, updated_ms) VALUES ($1, $2, $3, $4)")
            .bind(workspace)
            .bind(secret_ref)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, workspace, now, by, "identity.set", workspace, "").await?;
        tx.commit().await?;
        Ok(())
    }

    /// Forgets it; the reference it had, so the caller can destroy the secret.
    pub async fn clear(&self, workspace: &str, by: &str) -> Result<Option<String>, DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        let had = sqlx::query("SELECT secret_ref FROM workflow_identities WHERE workspace = $1")
            .bind(workspace)
            .fetch_optional(&mut *tx)
            .await?
            .map(|r| r.try_get::<String, _>("secret_ref"))
            .transpose()?;
        if had.is_some() {
            sqlx::query("DELETE FROM workflow_identities WHERE workspace = $1")
                .bind(workspace)
                .execute(&mut *tx)
                .await?;
            audit::record(&mut tx, workspace, now, by, "identity.clear", workspace, "").await?;
        }
        tx.commit().await?;
        Ok(had)
    }

    /// The agent versions pinned when an admin approved this version of a workflow; `None` when it is not approved.
    pub async fn approval(
        &self,
        workflow: &str,
        version: i64,
    ) -> Result<Option<BTreeMap<String, i64>>, DbError> {
        let row = sqlx::query(
            "SELECT agents FROM workflow_data_approvals WHERE workflow_id = $1 AND version = $2",
        )
        .bind(workflow)
        .bind(version)
        .fetch_optional(self.db.pool())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let agents: String = row.try_get("agents")?;
        // Unreadable pins are no approval: nothing is read on the strength of a record that cannot be understood.
        Ok(serde_json::from_str(&agents).ok())
    }

    pub async fn approve(
        &self,
        workspace: &str,
        workflow: &str,
        version: i64,
        agents: &BTreeMap<String, i64>,
        by: &str,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let pins = serde_json::to_string(agents).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("DELETE FROM workflow_data_approvals WHERE workflow_id = $1 AND version = $2")
            .bind(workflow)
            .bind(version)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO workflow_data_approvals (workflow_id, version, agents, approved_by, approved_ms) VALUES ($1, $2, $3, $4, $5)")
            .bind(workflow)
            .bind(version)
            .bind(&pins)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let detail = format!("version {version}, agents {pins}");
        audit::record(
            &mut tx,
            workspace,
            now,
            by,
            "workflow.data.approve",
            workflow,
            &detail,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn revoke(
        &self,
        workspace: &str,
        workflow: &str,
        version: i64,
        by: &str,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        let gone = sqlx::query(
            "DELETE FROM workflow_data_approvals WHERE workflow_id = $1 AND version = $2",
        )
        .bind(workflow)
        .bind(version)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if gone > 0 {
            let detail = format!("version {version}");
            audit::record(
                &mut tx,
                workspace,
                now,
                by,
                "workflow.data.revoke",
                workflow,
                &detail,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
