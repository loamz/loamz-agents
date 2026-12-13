//! What a deployment's customers used: tokens per five minutes, counted where the workspace's are, and the messages they sent.

use loamz_agents_kernel::Usage;
use sqlx::Row;

use super::Deployments;
use crate::{DbError, clock::now_ms};

const SLOT_MS: i64 = 5 * 60 * 1000;
const HOUR_MS: i64 = 60 * 60 * 1000;
const DAY_MS: i64 = 24 * HOUR_MS;

/// One day, by its start in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayUsage {
    pub day_ms: i64,
    pub tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeploymentUsage {
    /// Since midnight UTC.
    pub tokens_today: i64,
    pub messages_today: i64,
    pub customers_today: i64,
    /// The newest last; days with nothing are left out.
    pub days: Vec<DayUsage>,
}

fn today(now: i64) -> i64 {
    now - now % DAY_MS
}

/// Adds what a model used in a customer's conversation to its deployment; nothing for any other session.
pub(crate) async fn count(
    tx: &mut sqlx::AnyConnection,
    session: &str,
    now: i64,
    used: Usage,
) -> Result<(), DbError> {
    let big = |tokens: u64| i64::try_from(tokens).unwrap_or(i64::MAX);
    sqlx::query("INSERT INTO deployment_usage (deployment, slot_ms, input_tokens, output_tokens) \
         SELECT s.deployment, $2, $3, $4 FROM sessions s WHERE s.id = $1 AND s.deployment <> '' \
         ON CONFLICT (deployment, slot_ms) DO UPDATE SET input_tokens = deployment_usage.input_tokens + excluded.input_tokens, \
         output_tokens = deployment_usage.output_tokens + excluded.output_tokens")
        .bind(session)
        .bind(now - now % SLOT_MS)
        .bind(big(used.input_tokens))
        .bind(big(used.output_tokens))
        .execute(tx)
        .await?;
    Ok(())
}

impl Deployments {
    /// Tokens used since midnight UTC.
    pub async fn tokens_today(&self, id: &str) -> Result<i64, DbError> {
        let row = sqlx::query("SELECT CAST(COALESCE(SUM(input_tokens + output_tokens), 0) AS BIGINT) AS used FROM deployment_usage WHERE deployment = $1 AND slot_ms >= $2")
            .bind(id)
            .bind(today(now_ms()))
            .fetch_one(self.db.pool())
            .await?;
        Ok(row.try_get("used")?)
    }

    /// Messages one customer sent in the last hour.
    pub async fn messages_last_hour(&self, id: &str, owner: &str) -> Result<i64, DbError> {
        let row = sqlx::query("SELECT COUNT(*) AS n FROM wakes w JOIN sessions s ON s.id = w.session_id WHERE s.deployment = $1 AND s.owner = $2 AND w.cause = 'message' AND w.due_ms >= $3")
            .bind(id)
            .bind(owner)
            .bind(now_ms() - HOUR_MS)
            .fetch_one(self.db.pool())
            .await?;
        Ok(row.try_get("n")?)
    }

    pub async fn usage(&self, id: &str, days: i64) -> Result<DeploymentUsage, DbError> {
        let start = today(now_ms());
        let rows = sqlx::query("SELECT slot_ms - slot_ms % 86400000 AS day, CAST(SUM(input_tokens + output_tokens) AS BIGINT) AS tokens \
             FROM deployment_usage WHERE deployment = $1 AND slot_ms >= $2 GROUP BY slot_ms - slot_ms % 86400000 ORDER BY day")
            .bind(id)
            .bind(start - (days - 1).max(0) * DAY_MS)
            .fetch_all(self.db.pool())
            .await?;
        let days = rows
            .iter()
            .map(|row| {
                Ok(DayUsage {
                    day_ms: row.try_get("day")?,
                    tokens: row.try_get("tokens")?,
                })
            })
            .collect::<Result<Vec<_>, DbError>>()?;
        let sent = sqlx::query("SELECT COUNT(*) AS n, COUNT(DISTINCT s.owner) AS customers FROM wakes w JOIN sessions s ON s.id = w.session_id \
             WHERE s.deployment = $1 AND w.cause = 'message' AND w.due_ms >= $2")
            .bind(id)
            .bind(start)
            .fetch_one(self.db.pool())
            .await?;
        Ok(DeploymentUsage {
            tokens_today: days
                .iter()
                .find(|d| d.day_ms == start)
                .map_or(0, |d| d.tokens),
            messages_today: sent.try_get("n")?,
            customers_today: sent.try_get("customers")?,
            days,
        })
    }
}
