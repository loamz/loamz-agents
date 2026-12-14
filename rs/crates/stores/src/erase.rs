//! Erasing a person from a workspace. What they said and what was said to them goes; what the workspace needs to keep goes on without
//! their name. All in one transaction, so a person is either erased or not.
//!
//! - Their conversations are deleted, and the runs of workflows they started lose their inputs, outputs and errors. What was used stays
//!   counted, so erasing cannot give a budget back.
//! - Agents and workflows they never published are deleted; published ones stay for the workspace, owned by "erased".
//! - Every other place that names them names "erased".
//! - The audit trail is not rewritten: it is the record of who did what, and rewriting it would break its chain.

use sqlx::{AssertSqlSafe, Row};

use crate::{
    Db, DbError, audit,
    clock::now_ms,
    people::FORGET,
    workflows::{self, Workflows},
};

/// The name left where a person's was.
pub const ERASED: &str = "erased";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Erased {
    pub conversations: i64,
    pub workflow_runs: i64,
    pub agents_deleted: i64,
    pub workflows_deleted: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Erasure {
    Done(Erased),
    /// Something of theirs is still running; it has been told to stop. Ask again.
    Busy,
}

#[derive(Clone)]
pub struct Eraser {
    db: Db,
}

/// Their conversations, with everything in them, and their name on the tasks that answered. Each statement takes the workspace and the
/// person.
const CONVERSATIONS: [&str; 2] = [
    "UPDATE tasks SET person = 'erased', reason = '', pinned = '', state = CASE WHEN state = 'queued' THEN 'stopped' ELSE state END WHERE workspace = $1 AND person = $2",
    "DELETE FROM sessions WHERE workspace = $1 AND owner = $2 AND kind IN ('chat', 'step')",
];

/// What they typed or decided in workflow runs, and the events they published.
const WORKFLOW_RUNS: [&str; 5] = [
    "UPDATE workflow_steps SET output = '', error = '' WHERE run_id IN (SELECT id FROM workflow_runs WHERE workspace = $1 AND started_by = $2)",
    "UPDATE workflow_steps SET output = '', error = '', decided_by = 'erased' WHERE decided_by = $2 AND run_id IN (SELECT id FROM workflow_runs WHERE workspace = $1)",
    "UPDATE workflow_runs SET input = 'null', started_by = 'erased' WHERE workspace = $1 AND started_by = $2",
    "DELETE FROM approvals WHERE run_id IN (SELECT id FROM workflow_runs WHERE workspace = $1 AND started_by = 'erased')",
    "UPDATE events SET body = 'null', sender = 'erased' WHERE workspace = $1 AND sender = $2",
];

/// What they never shared with the workspace.
const UNPUBLISHED: [&str; 3] = [
    "DELETE FROM agents WHERE workspace = $1 AND owner = $2 AND published_version = 0",
    "DELETE FROM skills WHERE workspace = $1 AND owner = $2 AND published_version = 0",
    "DELETE FROM workflows WHERE workspace = $1 AND owner = $2 AND published_version = 0",
];

/// Where their name stays on something the workspace keeps.
const NAMES: [&str; 21] = [
    "UPDATE sessions SET owner = 'erased' WHERE workspace = $1 AND owner = $2",
    "UPDATE sessions SET approved_by = 'erased' WHERE workspace = $1 AND approved_by = $2",
    "UPDATE triggers SET created_by = 'erased' WHERE workspace = $1 AND created_by = $2",
    "UPDATE approvals SET decided_by = 'erased' WHERE workspace = $1 AND decided_by = $2",
    "DELETE FROM installs WHERE workspace = $1 AND owner = $2",
    "DELETE FROM invitations WHERE workspace = $1 AND email IN (SELECT email FROM people WHERE subject = $2)",
    "UPDATE invitations SET invited_by = 'erased' WHERE workspace = $1 AND invited_by = $2",
    FORGET,
    "DELETE FROM members WHERE workspace = $1 AND subject = $2",
    "UPDATE members SET added_by = 'erased' WHERE workspace = $1 AND added_by = $2",
    "UPDATE workspaces SET created_by = 'erased' WHERE id = $1 AND created_by = $2",
    "UPDATE agent_versions SET created_by = 'erased' WHERE created_by = $2 AND agent_id IN (SELECT id FROM agents WHERE workspace = $1)",
    "UPDATE skills SET owner = 'erased' WHERE workspace = $1 AND owner = $2",
    "UPDATE agents SET owner = 'erased' WHERE workspace = $1 AND owner = $2",
    "UPDATE workflow_versions SET created_by = 'erased' WHERE created_by = $2 AND workflow_id IN (SELECT id FROM workflows WHERE workspace = $1)",
    "UPDATE workflow_data_approvals SET approved_by = 'erased' WHERE approved_by = $2 AND workflow_id IN (SELECT id FROM workflows WHERE workspace = $1)",
    "UPDATE workflows SET owner = 'erased' WHERE workspace = $1 AND owner = $2",
    "UPDATE connections SET owner = 'erased' WHERE workspace = $1 AND owner = $2",
    "UPDATE collections SET owner = 'erased' WHERE workspace = $1 AND owner = $2",
    "UPDATE import_jobs SET owner = 'erased', error = CASE WHEN state = 'running' THEN 'stopped' ELSE error END, state = CASE WHEN state = 'running' THEN 'failed' ELSE state END WHERE owner = $2 AND collection_id IN (SELECT id FROM collections WHERE workspace = $1)",
    "UPDATE budget_limits SET set_by = 'erased' WHERE workspace = $1 AND set_by = $2",
];

impl Eraser {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Stops what still goes on for the person, because it would write after the erase. `true` when something has to come to its end first.
    async fn stop(&self, workspace: &str, person: &str, by: &str) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let runs = workflows::stop_runs_started_by(&mut tx, person, now).await?;
        let going = sqlx::query("SELECT 1 FROM tasks t LEFT JOIN sessions s ON s.id = t.subject WHERE t.workspace = $1 AND t.state = 'running' AND (t.person = $2 OR (s.kind = 'step' AND s.owner = $2)) LIMIT 1")
            .bind(workspace)
            .bind(person)
            .fetch_optional(&mut *tx)
            .await?
            .is_some();
        if going {
            audit::record(&mut tx, now, by, "person.erase.stopping", person, "").await?;
        }
        tx.commit().await?;
        // Not under the workspace's lock, which a turn that is just saved waits for while it holds its task.
        Workflows::new(self.db.clone())
            .stop_run_tasks(&runs)
            .await?;
        let mut tx = self.db.pool().begin().await?;
        let told = sqlx::query(
            "UPDATE tasks SET stop = 1 WHERE workspace = $1 AND person = $2 AND state = 'running'",
        )
        .bind(workspace)
        .bind(person)
        .execute(&mut *tx)
        .await?;
        if told.rows_affected() > 0 {
            self.db.ring_stop(&mut tx).await?;
        }
        tx.commit().await?;
        Ok(going || told.rows_affected() > 0)
    }

    /// Erases `person` from `workspace`, asked for by `by`.
    pub async fn erase(&self, workspace: &str, person: &str, by: &str) -> Result<Erasure, DbError> {
        if self.stop(workspace, person, by).await? {
            return Ok(Erasure::Busy);
        }
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let count =
            async |tx: &mut sqlx::AnyConnection, sql: &'static str| -> Result<i64, DbError> {
                Ok(sqlx::query(sql)
                    .bind(workspace)
                    .bind(person)
                    .fetch_one(&mut *tx)
                    .await?
                    .try_get("n")?)
            };
        let erased = Erased {
            conversations: count(&mut tx, "SELECT CAST(COUNT(*) AS BIGINT) AS n FROM sessions WHERE workspace = $1 AND owner = $2 AND kind = 'chat'").await?,
            workflow_runs: count(&mut tx, "SELECT CAST(COUNT(*) AS BIGINT) AS n FROM workflow_runs WHERE workspace = $1 AND started_by = $2").await?,
            agents_deleted: count(&mut tx, "SELECT CAST(COUNT(*) AS BIGINT) AS n FROM agents WHERE workspace = $1 AND owner = $2 AND published_version = 0").await?,
            workflows_deleted: count(&mut tx, "SELECT CAST(COUNT(*) AS BIGINT) AS n FROM workflows WHERE workspace = $1 AND owner = $2 AND published_version = 0").await?,
        };
        for sql in CONVERSATIONS
            .into_iter()
            .chain(WORKFLOW_RUNS)
            .chain(UNPUBLISHED)
            .chain(NAMES)
        {
            sqlx::query(AssertSqlSafe(sql))
                .bind(workspace)
                .bind(person)
                .execute(&mut *tx)
                .await?;
        }
        let detail = format!(
            "{} conversations, {} workflow runs, {} agents, {} workflows",
            erased.conversations,
            erased.workflow_runs,
            erased.agents_deleted,
            erased.workflows_deleted
        );
        audit::record(&mut tx, now, by, "person.erase", person, &detail).await?;
        tx.commit().await?;
        Ok(Erasure::Done(erased))
    }
}
