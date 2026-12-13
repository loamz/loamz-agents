//! The keys of deployments. Only a hash of a key is kept: the key itself is shown once, when it is made.

use sqlx::{AssertSqlSafe, Row};

use super::{Deployment, Deployments, QUALIFIED, deployment};
use crate::{DbError, audit, clock::new_id, clock::now_ms};

/// Two at a time, so that a key can be replaced without a moment in which the app has none.
const MAX_KEYS: i64 = 2;
/// Saying when a key was last used is not worth a write for every request.
const TOUCH_EVERY_MS: i64 = 60_000;
const PREFIX: &str = "lzk_";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeploymentKey {
    pub id: String,
    pub last4: String,
    pub created_by: String,
    pub created_ms: i64,
    pub last_used_ms: i64,
}

/// A key as it is made: the only time `key` is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewKey {
    pub id: String,
    pub key: String,
    pub last4: String,
    pub created_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyAdded {
    Added(NewKey),
    NotFound,
    /// It has as many keys as it may: revoke one first.
    Full,
}

fn hash(key: &str) -> String {
    super::sha256_hex(key)
}

/// 244 random bits from the system's generator, in two version 4 UUIDs.
fn new_key() -> String {
    let random = || uuid::Uuid::new_v4().simple().to_string();
    format!("{PREFIX}{}{}", random(), random())
}

impl Deployments {
    pub async fn keys(&self, id: &str) -> Result<Vec<DeploymentKey>, DbError> {
        sqlx::query("SELECT id, last4, created_by, created_ms, last_used_ms FROM deployment_keys WHERE deployment = $1 ORDER BY created_ms, id")
            .bind(id)
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|row| {
                Ok(DeploymentKey {
                    id: row.try_get("id")?,
                    last4: row.try_get("last4")?,
                    created_by: row.try_get("created_by")?,
                    created_ms: row.try_get("created_ms")?,
                    last_used_ms: row.try_get("last_used_ms")?,
                })
            })
            .collect()
    }

    pub async fn add_key(&self, workspace: &str, id: &str, by: &str) -> Result<KeyAdded, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let found = sqlx::query("SELECT (SELECT COUNT(*) FROM deployment_keys k WHERE k.deployment = d.id) AS keys FROM deployments d WHERE d.workspace = $1 AND d.id = $2")
            .bind(workspace)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(found) = found else {
            return Ok(KeyAdded::NotFound);
        };
        if found.try_get::<i64, _>("keys")? >= MAX_KEYS {
            return Ok(KeyAdded::Full);
        }
        let (key, now) = (new_key(), now_ms());
        let made = NewKey {
            id: format!("key_{}", new_id().replace('-', "")),
            last4: key[key.len() - 4..].to_owned(),
            key,
            created_ms: now,
        };
        sqlx::query("INSERT INTO deployment_keys (id, deployment, hash, last4, created_by, created_ms, last_used_ms) VALUES ($1, $2, $3, $4, $5, $6, 0)")
            .bind(&made.id)
            .bind(id)
            .bind(hash(&made.key))
            .bind(&made.last4)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now, by, "deployment.key.add", id, &made.id).await?;
        tx.commit().await?;
        Ok(KeyAdded::Added(made))
    }

    /// Refused from the next request on. `false` when there is no such key.
    pub async fn revoke_key(
        &self,
        workspace: &str,
        id: &str,
        key: &str,
        by: &str,
    ) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let gone = sqlx::query("DELETE FROM deployment_keys WHERE id = $1 AND deployment IN (SELECT d.id FROM deployments d WHERE d.workspace = $2 AND d.id = $3)")
            .bind(key)
            .bind(workspace)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if gone.rows_affected() == 0 {
            return Ok(false);
        }
        audit::record(&mut tx, now_ms(), by, "deployment.key.revoke", id, key).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// The deployment a key opens, and the key's id; on or off, so the caller can tell which.
    pub async fn by_key(&self, key: &str) -> Result<Option<(Deployment, String)>, DbError> {
        if !key.starts_with(PREFIX) {
            return Ok(None);
        }
        let row = sqlx::query(AssertSqlSafe(format!(
            "SELECT {QUALIFIED}, k.id AS key_id, k.last_used_ms AS key_used_ms FROM deployment_keys k JOIN deployments d ON d.id = k.deployment WHERE k.hash = $1"
        )))
        .bind(hash(key))
        .fetch_optional(self.db.pool())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let key_id: String = row.try_get("key_id")?;
        let now = now_ms();
        if row.try_get::<i64, _>("key_used_ms")? < now - TOUCH_EVERY_MS {
            sqlx::query("UPDATE deployment_keys SET last_used_ms = $1 WHERE id = $2")
                .bind(now)
                .bind(&key_id)
                .execute(self.db.pool())
                .await?;
        }
        Ok(Some((deployment(&row)?, key_id)))
    }

    /// Whether a key still opens a deployment that is on: a stream opened with it ends when it does not.
    pub async fn key_opens(&self, key_id: &str) -> Result<bool, DbError> {
        let found = sqlx::query("SELECT 1 FROM deployment_keys k JOIN deployments d ON d.id = k.deployment WHERE k.id = $1 AND d.enabled = 1")
            .bind(key_id)
            .fetch_optional(self.db.pool())
            .await?;
        Ok(found.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_long_random_and_kept_only_as_its_hash() {
        let (one, two) = (new_key(), new_key());
        assert_ne!(one, two);
        assert_eq!(one.len(), PREFIX.len() + 64);
        assert_eq!(hash(&one).len(), 64);
        assert_ne!(hash(&one), one);
    }
}
