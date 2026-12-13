//! What a workspace may spend. Limits are in tokens over rolling windows (5 hours, 7 days, 30 days), each set or not on its own. What
//! a model used is counted in the same transaction that saves its answer, and a call that is under way holds back what it may cost.

use sqlx::Row;

use crate::{Db, DbError, audit, clock::now_ms};

const HOUR_MS: i64 = 60 * 60 * 1000;

/// A rolling window a limit is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    FiveHours,
    Week,
    Month,
}

impl Window {
    /// Shortest first.
    pub const ALL: [Self; 3] = [Self::FiveHours, Self::Week, Self::Month];

    /// Its name in the database and in the API.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::FiveHours => "5h",
            Self::Week => "week",
            Self::Month => "month",
        }
    }

    #[must_use]
    pub const fn hours(self) -> i64 {
        match self {
            Self::FiveHours => 5,
            Self::Week => 7 * 24,
            Self::Month => 30 * 24,
        }
    }

    /// What people call it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::FiveHours => "5-hour",
            Self::Week => "7-day",
            Self::Month => "30-day",
        }
    }

    /// What a person is told when it is all used.
    #[must_use]
    pub fn used_up(self) -> String {
        format!("the workspace has used its {} token limit", self.label())
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.key() == key)
    }
}

/// Tokens used or held back in a window.
async fn spent(
    tx: &mut sqlx::AnyConnection,
    workspace: &str,
    now: i64,
    window: Window,
) -> Result<i64, DbError> {
    Ok(sqlx::query(SPENT)
        .bind(workspace)
        .bind(now - window.hours() * HOUR_MS)
        .fetch_one(&mut *tx)
        .await?
        .try_get("used")?)
}

/// What sessions used, what the calls of a model that are under way may cost, and the steps of workflow runs (counted once they have
/// ended).
const SPENT: &str = "SELECT CAST(COALESCE((SELECT SUM(s.tokens) FROM workflow_steps s JOIN workflow_runs w ON w.id = s.run_id WHERE w.workspace = $1 AND s.updated_ms >= $2), 0) + COALESCE((SELECT SUM(u.input_tokens + u.output_tokens) FROM token_usage u WHERE u.workspace = $1 AND u.slot_ms >= $2), 0) + COALESCE((SELECT SUM(k.reserved) FROM tasks k WHERE k.workspace = $1 AND k.state = 'running'), 0) AS BIGINT) AS used";

/// The limits a workspace has.
async fn limits(
    tx: &mut sqlx::AnyConnection,
    workspace: &str,
) -> Result<Vec<(Window, i64)>, DbError> {
    let rows = sqlx::query("SELECT span, tokens FROM budget_limits WHERE workspace = $1")
        .bind(workspace)
        .fetch_all(&mut *tx)
        .await?;
    let mut set = vec![];
    for window in Window::ALL {
        for row in &rows {
            if row.try_get::<String, _>("span")? == window.key() {
                set.push((window, row.try_get("tokens")?));
            }
        }
    }
    Ok(set)
}

/// The window a run that would hold back `reserve` tokens now would take the workspace past, if any (the shortest). Called inside
/// the transaction that opens the run, so two runs cannot both pass on the last of it.
pub(crate) async fn over(
    tx: &mut sqlx::AnyConnection,
    workspace: &str,
    now: i64,
    reserve: i64,
) -> Result<Option<Window>, DbError> {
    for (window, limit) in limits(tx, workspace).await? {
        if spent(tx, workspace, now, window)
            .await?
            .saturating_add(reserve.max(1))
            > limit
        {
            return Ok(Some(window));
        }
    }
    Ok(None)
}

/// Adds what a call of a model used.
pub(crate) async fn count(
    tx: &mut sqlx::AnyConnection,
    workspace: &str,
    now: i64,
    used: loamz_agents_kernel::Usage,
) -> Result<(), DbError> {
    const SLOT_MS: i64 = 5 * 60 * 1000;
    let big = |tokens: u64| i64::try_from(tokens).unwrap_or(i64::MAX);
    sqlx::query("INSERT INTO token_usage (workspace, slot_ms, input_tokens, output_tokens, cached_tokens) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (workspace, slot_ms) DO UPDATE SET input_tokens = token_usage.input_tokens + excluded.input_tokens, output_tokens = token_usage.output_tokens + excluded.output_tokens, cached_tokens = token_usage.cached_tokens + excluded.cached_tokens")
        .bind(workspace)
        .bind(now - now % SLOT_MS)
        .bind(big(used.input_tokens))
        .bind(big(used.output_tokens))
        .bind(big(used.cached_tokens))
        .execute(tx)
        .await?;
    Ok(())
}

/// Whether the workspace has any limit. Only then do turns have to wait for each other before they spend.
pub(crate) async fn limited(
    tx: &mut sqlx::AnyConnection,
    workspace: &str,
) -> Result<bool, DbError> {
    Ok(!limits(tx, workspace).await?.is_empty())
}

/// One window of a workspace's budget and how much of it is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub window: Window,
    /// The limit in tokens, or none when this window is not limited.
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

    /// Every window, shortest first, limited or not.
    pub async fn usage(&self, workspace: &str) -> Result<Vec<Usage>, DbError> {
        let mut tx = self.db.pool().begin().await?;
        let set = limits(&mut tx, workspace).await?;
        let now = now_ms();
        let mut usage = vec![];
        for window in Window::ALL {
            usage.push(Usage {
                window,
                limit: set.iter().find(|(w, _)| *w == window).map(|(_, t)| *t),
                used: spent(&mut tx, workspace, now, window).await?,
            });
        }
        tx.commit().await?;
        Ok(usage)
    }

    /// The window whose budget is all used, if any (a message and a workflow step are refused then).
    pub async fn exhausted(&self, workspace: &str) -> Result<Option<Window>, DbError> {
        let mut tx = self.db.pool().begin().await?;
        let over = over(&mut tx, workspace, now_ms(), 0).await?;
        tx.commit().await?;
        Ok(over)
    }

    /// Sets one window's limit (`None` takes it away), and says so in the audit trail.
    pub async fn set(
        &self,
        workspace: &str,
        actor: &str,
        window: Window,
        tokens: Option<i64>,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        sqlx::query("DELETE FROM budget_limits WHERE workspace = $1 AND span = $2")
            .bind(workspace)
            .bind(window.key())
            .execute(&mut *tx)
            .await?;
        let (action, detail) = match tokens {
            Some(t) => {
                sqlx::query("INSERT INTO budget_limits (workspace, span, tokens, set_by, updated_ms) VALUES ($1, $2, $3, $4, $5)")
                    .bind(workspace)
                    .bind(window.key())
                    .bind(t)
                    .bind(actor)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                (
                    "budget.set",
                    format!("{t} tokens, {} limit", window.label()),
                )
            }
            None => ("budget.clear", format!("no {} limit", window.label())),
        };
        audit::record(&mut tx, now, actor, action, workspace, &detail).await?;
        tx.commit().await?;
        Ok(())
    }
}
