//! What a workspace may spend. The limit is in tokens over a rolling 30 days; what is spent is read from the runs themselves (a run
//! that is going holds back its reservation, a finished one counts what it used), so there is no counter to drift from the truth.

use sqlx::Row;

use crate::{Db, DbError, audit, clock::now_ms};

/// The window the limit is over.
pub const WINDOW_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// Tokens used or held back in the window.
async fn spent(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    workspace: &str,
    now: i64,
) -> Result<i64, DbError> {
    Ok(sqlx::query(SPENT)
        .bind(workspace)
        .bind(now - WINDOW_MS)
        .fetch_one(&mut **tx)
        .await?
        .try_get("used")?)
}

const SPENT: &str = "SELECT CAST(COALESCE(SUM(CASE WHEN r.state = 'running' THEN r.reserved_tokens ELSE r.input_tokens + r.output_tokens END), 0) AS BIGINT) AS used FROM runs r JOIN threads t ON t.id = r.thread_id WHERE t.workspace = $1 AND r.started_ms >= $2";

/// Whether a run that would hold back `reserve` tokens now would take the workspace past its limit. Called inside the transaction
/// that opens the run, so two runs cannot both pass on the last of it.
pub(crate) async fn over(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    workspace: &str,
    now: i64,
    reserve: i64,
) -> Result<bool, DbError> {
    let Some(limit) = sqlx::query("SELECT tokens FROM budgets WHERE workspace = $1")
        .bind(workspace)
        .fetch_optional(&mut **tx)
        .await?
    else {
        return Ok(false);
    };
    let limit: i64 = limit.try_get("tokens")?;
    Ok(spent(tx, workspace, now)
        .await?
        .saturating_add(reserve.max(1))
        > limit)
}

/// A workspace's budget and how much of it is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// The limit in tokens, or none when the workspace is not limited.
    pub limit: Option<i64>,
    pub used: i64,
}

#[derive(Clone)]
pub struct Budgets {
    db: Db,
}

impl Budgets {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn usage(&self, workspace: &str) -> Result<Usage, DbError> {
        let mut tx = self.db.pool().begin().await?;
        let limit = sqlx::query("SELECT tokens FROM budgets WHERE workspace = $1")
            .bind(workspace)
            .fetch_optional(&mut *tx)
            .await?
            .map(|r| r.try_get::<i64, _>("tokens"))
            .transpose()?;
        let used = spent(&mut tx, workspace, now_ms()).await?;
        tx.commit().await?;
        Ok(Usage { limit, used })
    }

    /// Sets the limit (`None` takes it away), and says so in the audit trail.
    pub async fn set(
        &self,
        workspace: &str,
        actor: &str,
        tokens: Option<i64>,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("DELETE FROM budgets WHERE workspace = $1")
            .bind(workspace)
            .execute(&mut *tx)
            .await?;
        let (action, detail) = match tokens {
            Some(t) => {
                sqlx::query("INSERT INTO budgets (workspace, tokens, set_by, updated_ms) VALUES ($1, $2, $3, $4)")
                    .bind(workspace)
                    .bind(t)
                    .bind(actor)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                ("budget.set", format!("{t} tokens per 30 days"))
            }
            None => ("budget.clear", "no limit".to_owned()),
        };
        audit::record(&mut tx, workspace, now, actor, action, workspace, &detail).await?;
        tx.commit().await?;
        Ok(())
    }
}
