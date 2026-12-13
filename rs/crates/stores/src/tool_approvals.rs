//! Which workflow versions an admin lets use the tools of their agents. Nobody is there when a workflow runs, so its tools act with the
//! secrets of the workspace's connections.

use std::collections::BTreeMap;

use sqlx::Row;

use crate::{Db, DbError, audit, clock::now_ms};

#[derive(Clone)]
pub struct ToolApprovals {
    db: Db,
}

impl ToolApprovals {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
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
        let mut tx = self.db.change(workspace).await?;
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
            now,
            by,
            "workflow.tools.approve",
            workflow,
            &detail,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn withdraw(
        &self,
        workspace: &str,
        workflow: &str,
        version: i64,
        by: &str,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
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
                now,
                by,
                "workflow.tools.withdraw",
                workflow,
                &detail,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
