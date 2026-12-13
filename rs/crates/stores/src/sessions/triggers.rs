//! What wakes a session again and again: a schedule, or whatever happens on a topic.

use loamz_agents_kernel::Cause;
use loamz_agents_runtime::{BadSchedule, Lane, Schedule};
use sqlx::{AnyConnection, AssertSqlSafe, Row, any::AnyRow};

use super::{
    SessionKind, Sessions, known, turn,
    wakes::{Wake, put},
};
use crate::{
    DbError, audit,
    clock::{new_id, now_ms},
    db::Engine,
    tasks::{Held, queue},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When<'a> {
    /// Five cron fields, read in a time zone.
    Schedule {
        cron: &'a str,
        zone: &'a str,
    },
    Topic(&'a str),
}

/// What wakes a session again and again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub id: String,
    /// The topic it listens to; empty for a schedule.
    pub topic: String,
    pub cron: String,
    pub zone: String,
    /// What the agent is told when it is time.
    pub body: String,
    pub created_by: String,
}

/// The next time of a schedule as a wake-up. Only the next one is ever kept.
async fn put_next(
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

fn trigger(row: &AnyRow) -> Result<Trigger, DbError> {
    Ok(Trigger {
        id: row.try_get("id")?,
        topic: row.try_get("topic")?,
        cron: row.try_get("cron")?,
        zone: row.try_get("zone")?,
        body: row.try_get("body")?,
        created_by: row.try_get("created_by")?,
    })
}

impl Sessions {
    /// Wakes a session from now on, by a schedule or whenever something happens on a topic. `body` is what it is told when it is time.
    pub async fn add_trigger(
        &self,
        workspace: &str,
        session: &str,
        when: When<'_>,
        body: &str,
        by: &str,
    ) -> Result<Result<String, BadSchedule>, DbError> {
        let mut tx = self.db.change(workspace).await?;
        if !known(&mut tx, workspace, session)
            .await?
            .is_some_and(|s| s.kind == SessionKind::Named)
        {
            return Ok(Err(BadSchedule(
                "only an agent that works by itself can be woken",
            )));
        }
        let id = new_id();
        let now_db = self.db.engine.now();
        let now: i64 = sqlx::query(AssertSqlSafe(format!("SELECT {now_db} AS now_ms")))
            .fetch_one(&mut *tx)
            .await?
            .try_get("now_ms")?;
        let (topic, cron, zone) = match when {
            When::Topic(topic) => (topic, "", ""),
            When::Schedule { cron, zone } => ("", cron, zone),
        };
        sqlx::query("INSERT INTO triggers (id, workspace, session_id, topic, cron, zone, body, created_by, created_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)")
            .bind(&id)
            .bind(workspace)
            .bind(session)
            .bind(topic)
            .bind(cron)
            .bind(zone)
            .bind(body)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        if !cron.is_empty() {
            let due = match Schedule::new(cron, zone).and_then(|s| s.after(now)) {
                Ok(due) => due,
                Err(bad) => return Ok(Err(bad)),
            };
            put_next(self.db.engine, &mut tx, session, &id, body, due).await?;
            let turn = turn(workspace, session, Lane::Background, Some(due), None);
            queue(&self.db, &mut tx, &turn).await?;
        }
        audit::record(&mut tx, now_ms(), by, "trigger.add", &id, session).await?;
        tx.commit().await?;
        Ok(Ok(id))
    }

    pub async fn triggers(&self, workspace: &str, session: &str) -> Result<Vec<Trigger>, DbError> {
        sqlx::query("SELECT id, topic, cron, zone, body, created_by FROM triggers WHERE workspace = $1 AND session_id = $2 ORDER BY created_ms, id")
            .bind(workspace)
            .bind(session)
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(trigger)
            .collect()
    }

    /// Takes a trigger away, with the time it was waiting for.
    pub async fn remove_trigger(
        &self,
        workspace: &str,
        id: &str,
        by: &str,
    ) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let gone = sqlx::query("DELETE FROM triggers WHERE id = $1 AND workspace = $2")
            .bind(id)
            .bind(workspace)
            .execute(&mut *tx)
            .await?;
        if gone.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query("DELETE FROM wakes WHERE trigger_id = $1 AND taken_ms = 0")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now_ms(), by, "trigger.remove", id, "").await?;
        tx.commit().await?;
        Ok(true)
    }
}
