//! Schedules of always-on agents: only the next time is ever kept as a wake-up, and taking it in adds the one after.

use loamz_agents_kernel::Cause;
use loamz_agents_runtime::Schedule;
use sqlx::{AnyConnection, Row};

use super::wakes::{Wake, put};
use crate::{DbError, db::Engine, tasks::Held};

/// The next time of a schedule as a wake-up. Only the next one is ever kept.
pub(crate) async fn put_next(
    engine: Engine,
    tx: &mut AnyConnection,
    session: &str,
    trigger: &str,
    body: &str,
    due_ms: i64,
) -> Result<(), DbError> {
    let origin = format!("schedule/{trigger}/{due_ms}");
    let wake = Wake {
        session,
        origin: &origin,
        cause: Cause::Schedule,
        trigger,
        event: "",
        body,
        files: &[],
        due_ms: Some(due_ms),
    };
    put(engine, tx, &wake).await.map(drop)
}

/// Counted from now: times that were missed while no server ran are not made up for.
pub(super) async fn again(
    engine: Engine,
    tx: &mut AnyConnection,
    held: &Held,
    trigger: &str,
) -> Result<(), DbError> {
    let Some(row) = sqlx::query("SELECT cron, zone, body FROM triggers WHERE id = $1")
        .bind(trigger)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(());
    };
    let (cron, zone): (String, String) = (row.try_get("cron")?, row.try_get("zone")?);
    // It could be read when it was made. If it never comes again, that is the end of it.
    if let Ok(due) = Schedule::new(&cron, &zone).and_then(|s| s.after(held.now_ms)) {
        let body: String = row.try_get("body")?;
        put_next(engine, tx, &held.subject, trigger, &body, due).await?;
    }
    Ok(())
}
