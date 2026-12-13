//! Keeping hold of a task: the first thing that every save of its work does.

use loamz_agents_kernel::Usage;
use loamz_agents_runtime::{Lane, Owned, TaskError};
use sqlx::{AnyConnection, AssertSqlSafe, Row};

use super::{LEASE_MS, failed};
use crate::Db;

/// A task that is held for the rest of the transaction.
#[derive(Debug)]
pub(crate) struct Held {
    pub workspace: String,
    pub subject: String,
    pub person: String,
    pub bound: String,
    pub lane: Lane,
    /// Somebody asked for it to stop.
    pub stop: bool,
    /// The database's clock.
    pub now_ms: i64,
}

/// What a save has to say about the task itself.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Progress {
    /// Something is saved that will not have to be done again: servers lost before this no longer count.
    pub made: bool,
    pub used: Usage,
    /// What the next call of the model may cost.
    pub reserve: i64,
}

fn big(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

/// Renews the lease of a task that this server still holds, or says that it was lost. Until the transaction ends nobody else can take
/// the task.
pub(crate) async fn hold(
    db: &Db,
    tx: &mut AnyConnection,
    owned: &Owned,
    progress: Progress,
) -> Result<Held, TaskError> {
    let now = db.engine.now();
    let row = sqlx::query(AssertSqlSafe(format!(
        "UPDATE tasks SET lease_ms = {now} + {LEASE_MS}, lost = CASE WHEN $1 = 1 THEN 0 ELSE lost END, reserved = $2, \
         input_tokens = input_tokens + $3, output_tokens = output_tokens + $4, cached_tokens = cached_tokens + $5 \
         WHERE id = $6 AND generation = $7 AND state = 'running' AND lease_ms > {now} \
         RETURNING workspace, subject, person, bound, lane, stop, lease_ms"
    )))
    .bind(i64::from(progress.made))
    .bind(progress.reserve)
    .bind(big(progress.used.input_tokens))
    .bind(big(progress.used.output_tokens))
    .bind(big(progress.used.cached_tokens))
    .bind(&owned.id)
    .bind(owned.generation)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?
    .ok_or(TaskError::Lost)?;
    let lane: String = row.try_get("lane").map_err(failed)?;
    let lease: i64 = row.try_get("lease_ms").map_err(failed)?;
    Ok(Held {
        workspace: row.try_get("workspace").map_err(failed)?,
        subject: row.try_get("subject").map_err(failed)?,
        person: row.try_get("person").map_err(failed)?,
        bound: row.try_get("bound").map_err(failed)?,
        lane: Lane::parse(&lane)
            .ok_or_else(|| failed(sqlx::Error::Decode(format!("lane {lane}").into())))?,
        stop: row.try_get::<i64, _>("stop").map_err(failed)? != 0,
        now_ms: lease - i64::try_from(LEASE_MS).unwrap_or_default(),
    })
}
