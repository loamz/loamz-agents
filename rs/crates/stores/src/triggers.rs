//! What starts work again and again: a schedule wakes an always-on agent, and a topic wakes an always-on agent or starts a run of a
//! workflow. One table and one door for both.

use loamz_agents_kernel::Topic;
use loamz_agents_runtime::{BadSchedule, Lane, Schedule};
use sqlx::{AssertSqlSafe, Row, any::AnyRow};

use crate::{
    Db, DbError, audit,
    clock::now_ms,
    sessions::{SessionKind, put_next, turn},
    tasks::queue,
    workflows::Workflow,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When<'a> {
    Schedule { cron: &'a str, zone: &'a str }, // Five cron fields, read in a time zone
    Topic(&'a Topic),
}

/// What a trigger starts.
#[derive(Clone, Copy, Debug)]
pub enum TriggerTarget<'a> {
    AlwaysOnAgent(&'a str), // A session id
    Workflow(&'a Workflow),
}

#[derive(Clone, Copy, Debug)]
pub struct NewTrigger<'a> {
    pub workspace: &'a str,
    pub target: TriggerTarget<'a>,
    pub when: When<'a>,
    pub message: &'a str, // What an agent is told when its schedule comes
    pub by: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub id: String,
    pub session: Option<String>,  // The always-on agent it wakes
    pub workflow: Option<String>, // The workflow it starts
    pub topic: String,            // Empty for a schedule
    pub cron: String,
    pub zone: String,
    pub message: String,
    pub created_by: String,
    pub created_ms: i64,
}

const COLUMNS: &str =
    "id, session_id, workflow_id, topic, cron, zone, body, created_by, created_ms";

fn trigger(row: &AnyRow) -> Result<Trigger, DbError> {
    Ok(Trigger {
        id: row.try_get("id")?,
        session: row.try_get("session_id")?,
        workflow: row.try_get("workflow_id")?,
        topic: row.try_get("topic")?,
        cron: row.try_get("cron")?,
        zone: row.try_get("zone")?,
        message: row.try_get("body")?,
        created_by: row.try_get("created_by")?,
        created_ms: row.try_get("created_ms")?,
    })
}

#[derive(Clone)]
pub struct Triggers {
    db: Db,
}

fn first_occurrence(cron: &str, zone: &str) -> Result<Option<i64>, BadSchedule> {
    if cron.is_empty() {
        return Ok(None);
    }
    Schedule::new(cron, zone)?.after(now_ms()).map(Some)
}

impl Triggers {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Adds a trigger. A schedule's first time is queued at once. A workflow starts only on a topic.
    pub async fn add(&self, new: &NewTrigger<'_>) -> Result<Result<String, BadSchedule>, DbError> {
        let (session, workflow) = match new.target {
            TriggerTarget::AlwaysOnAgent(session) => (Some(session), None),
            TriggerTarget::Workflow(workflow) => (None, Some(workflow.id.as_str())),
        };
        let (topic, cron, zone) = match new.when {
            When::Topic(topic) => (topic.name(), "", ""),
            When::Schedule { .. } if workflow.is_some() => {
                return Ok(Err(BadSchedule("a workflow starts on a topic")));
            }
            When::Schedule { cron, zone } => ("", cron, zone),
        };
        let first_time = match first_occurrence(cron, zone) {
            Ok(time) => time,
            Err(error) => return Ok(Err(error)),
        };
        let mut tx = self.db.change(new.workspace).await?;
        if let Some(session) = session {
            let kind = sqlx::query("SELECT kind FROM sessions WHERE id = $1 AND workspace = $2")
                .bind(session)
                .bind(new.workspace)
                .fetch_optional(&mut *tx)
                .await?
                .map(|row| row.try_get::<String, _>("kind"))
                .transpose()?;
            if kind.as_deref() != Some(SessionKind::AlwaysOn.as_str()) {
                return Ok(Err(BadSchedule("only an always-on agent can be woken")));
            }
        }
        // Ordered by time, so triggers made in the same millisecond are still listed in the order they were made.
        let id = uuid::Uuid::now_v7().to_string();
        let now = self.db.engine.now();
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO triggers (id, workspace, session_id, workflow_id, topic, cron, zone, body, created_by, created_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, {now})"
        )))
        .bind(&id)
        .bind(new.workspace)
        .bind(session)
        .bind(workflow)
        .bind(topic)
        .bind(cron)
        .bind(zone)
        .bind(new.message)
        .bind(new.by)
        .execute(&mut *tx)
        .await?;

        if let (Some(session), Some(due)) = (session, first_time) {
            put_next(self.db.engine, &mut tx, session, &id, new.message, due).await?;
            let turn = turn(new.workspace, session, Lane::Background, Some(due), None);
            queue(&self.db, &mut tx, &turn).await?;
        }
        let target = session.or(workflow).unwrap_or_default();
        audit::record(&mut tx, now_ms(), new.by, "trigger.add", &id, target).await?;
        tx.commit().await?;
        Ok(Ok(id))
    }

    pub async fn of_agent(&self, workspace: &str, session: &str) -> Result<Vec<Trigger>, DbError> {
        self.list("session_id", workspace, session).await
    }

    pub async fn of_workflow(
        &self,
        workspace: &str,
        workflow: &str,
    ) -> Result<Vec<Trigger>, DbError> {
        self.list("workflow_id", workspace, workflow).await
    }

    async fn list(&self, column: &str, workspace: &str, id: &str) -> Result<Vec<Trigger>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM triggers WHERE workspace = $1 AND {column} = $2 ORDER BY created_ms, id"
        )))
        .bind(workspace)
        .bind(id)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(trigger)
        .collect()
    }

    pub async fn get(&self, workspace: &str, id: &str) -> Result<Option<Trigger>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM triggers WHERE workspace = $1 AND id = $2"
        )))
        .bind(workspace)
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?
        .as_ref()
        .map(trigger)
        .transpose()
    }

    /// Takes a trigger away, with the time it was waiting for. `false` when there was none.
    pub async fn remove(&self, workspace: &str, id: &str, by: &str) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let removed = sqlx::query("DELETE FROM triggers WHERE id = $1 AND workspace = $2")
            .bind(id)
            .bind(workspace)
            .execute(&mut *tx)
            .await?;
        if removed.rows_affected() == 0 {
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
