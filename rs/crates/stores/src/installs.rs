//! What each person switched on from the marketplace: the item, what it may do (kept as the JSON the server wrote) and whether it is
//! on. Every statement names the workspace and the person, so no query reaches another person's rows.

use sqlx::Row;

use crate::{Db, DbError, audit, clock::now_ms};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub item: String,
    /// The choices per group, as JSON.
    pub permissions: String,
    pub enabled: bool,
    pub installed_ms: i64,
}

#[derive(Clone)]
pub struct Installs {
    db: Db,
}

impl Installs {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// What the person has, in the order they added it.
    pub async fn list(&self, workspace: &str, owner: &str) -> Result<Vec<Install>, DbError> {
        sqlx::query("SELECT item, permissions, enabled, installed_ms FROM installs WHERE workspace = $1 AND owner = $2 ORDER BY installed_ms, item")
            .bind(workspace)
            .bind(owner)
            .fetch_all(self.db.pool())
            .await?
            .into_iter()
            .map(|r| {
                Ok(Install {
                    item: r.try_get("item")?,
                    permissions: r.try_get("permissions")?,
                    enabled: r.try_get::<i64, _>("enabled")? != 0,
                    installed_ms: r.try_get("installed_ms")?,
                })
            })
            .collect()
    }

    /// Adds or changes items together, with one audit entry each under `action`. An item the person already has keeps its date.
    pub async fn put(
        &self,
        workspace: &str,
        owner: &str,
        action: &str,
        items: &[(&str, &str, bool)],
    ) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        for (item, permissions, enabled) in items {
            let changed = sqlx::query("UPDATE installs SET permissions = $4, enabled = $5 WHERE workspace = $1 AND owner = $2 AND item = $3")
                .bind(workspace)
                .bind(owner)
                .bind(*item)
                .bind(*permissions)
                .bind(i64::from(*enabled))
                .execute(&mut *tx)
                .await?
                .rows_affected();
            if changed == 0 {
                sqlx::query("INSERT INTO installs (workspace, owner, item, permissions, enabled, installed_ms) VALUES ($1, $2, $3, $4, $5, $6)")
                    .bind(workspace)
                    .bind(owner)
                    .bind(*item)
                    .bind(*permissions)
                    .bind(i64::from(*enabled))
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
            }
            audit::record(&mut tx, now, owner, action, item, permissions).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Takes an item away; false when the person did not have it.
    pub async fn remove(&self, workspace: &str, owner: &str, item: &str) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let gone =
            sqlx::query("DELETE FROM installs WHERE workspace = $1 AND owner = $2 AND item = $3")
                .bind(workspace)
                .bind(owner)
                .bind(item)
                .execute(&mut *tx)
                .await?
                .rows_affected();
        if gone > 0 {
            audit::record(&mut tx, now, owner, "install.remove", item, "").await?;
        }
        tx.commit().await?;
        Ok(gone > 0)
    }
}
