//! The audit chain: every change is recorded in the transaction that makes it, and each entry holds the hash of the one before.

use sha2::{Digest, Sha256};
use sqlx::Row;

use crate::{Db, DbError, clock::now_ms, db::Change};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub seq: i64,
    pub at_ms: i64,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub detail: String,
}

fn digest(
    prev: &str,
    seq: i64,
    at_ms: i64,
    actor: &str,
    action: &str,
    target: &str,
    detail: &str,
) -> String {
    let mut h = Sha256::new();
    for part in [
        prev,
        &seq.to_string(),
        &at_ms.to_string(),
        actor,
        action,
        target,
        detail,
    ] {
        h.update(part.len().to_string().as_bytes());
        h.update(b":");
        h.update(part.as_bytes());
    }
    h.finalize().iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Adds an entry to the chain of the change's workspace. Holding the workspace's lock, no one else can be taking the same number.
pub(crate) async fn record(
    change: &mut Change,
    at_ms: i64,
    actor: &str,
    action: &str,
    target: &str,
    detail: &str,
) -> Result<(), DbError> {
    let workspace = change.workspace().to_owned();
    let workspace = workspace.as_str();
    let last =
        sqlx::query("SELECT seq, hash FROM audit WHERE workspace = $1 ORDER BY seq DESC LIMIT 1")
            .bind(workspace)
            .fetch_optional(&mut **change)
            .await?;
    let (seq, prev) = match last {
        Some(r) => (
            r.try_get::<i64, _>("seq")? + 1,
            r.try_get::<String, _>("hash")?,
        ),
        None => (1, String::new()),
    };
    let hash = digest(&prev, seq, at_ms, actor, action, target, detail);
    sqlx::query("INSERT INTO audit (workspace, seq, at_ms, actor, action, target, detail, prev_hash, hash) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)")
        .bind(workspace)
        .bind(seq)
        .bind(at_ms)
        .bind(actor)
        .bind(action)
        .bind(target)
        .bind(detail)
        .bind(prev)
        .bind(hash)
        .execute(&mut **change)
        .await?;
    Ok(())
}

#[derive(Clone)]
pub struct Audit {
    db: Db,
}

impl Audit {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Records a change that is not itself in the database (a file written or deleted).
    pub async fn note(
        &self,
        workspace: &str,
        actor: &str,
        action: &str,
        target: &str,
        detail: &str,
    ) -> Result<(), DbError> {
        let mut tx = self.db.change(workspace).await?;
        record(&mut tx, now_ms(), actor, action, target, detail).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The entries of a workspace after `after`, oldest first.
    pub async fn list(
        &self,
        workspace: &str,
        after: i64,
        limit: i64,
    ) -> Result<Vec<Entry>, DbError> {
        let rows = sqlx::query("SELECT seq, at_ms, actor, action, target, detail FROM audit WHERE workspace = $1 AND seq > $2 ORDER BY seq LIMIT $3")
            .bind(workspace)
            .bind(after)
            .bind(limit)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter()
            .map(|r| {
                Ok(Entry {
                    seq: r.try_get("seq")?,
                    at_ms: r.try_get("at_ms")?,
                    actor: r.try_get("actor")?,
                    action: r.try_get("action")?,
                    target: r.try_get("target")?,
                    detail: r.try_get("detail")?,
                })
            })
            .collect()
    }

    /// Whether the chain of a workspace is whole: every entry follows the one before and says what its hash says. The number of
    /// the first entry that is not, if any.
    pub async fn verify(&self, workspace: &str) -> Result<Option<i64>, DbError> {
        let rows = sqlx::query("SELECT seq, at_ms, actor, action, target, detail, prev_hash, hash FROM audit WHERE workspace = $1 ORDER BY seq")
            .bind(workspace)
            .fetch_all(self.db.pool())
            .await?;
        let mut prev = String::new();
        for (expected, r) in (1..).zip(rows.iter()) {
            let seq: i64 = r.try_get("seq")?;
            let (at, actor, action, target, detail): (i64, String, String, String, String) = (
                r.try_get("at_ms")?,
                r.try_get("actor")?,
                r.try_get("action")?,
                r.try_get("target")?,
                r.try_get("detail")?,
            );
            let stored: String = r.try_get("hash")?;
            if seq != expected
                || r.try_get::<String, _>("prev_hash")? != prev
                || digest(&prev, seq, at, &actor, &action, &target, &detail) != stored
            {
                return Ok(Some(seq));
            }
            prev = stored;
        }
        Ok(None)
    }
}
