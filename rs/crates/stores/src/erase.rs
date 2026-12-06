//! Erasing a person from a workspace. What they said and what was said to them goes; what the workspace needs to keep goes on without
//! their name. All in one transaction, so a person is either erased or not.
//!
//! - Conversations and the runs of workflows they started: messages, run events, titles, inputs, outputs and errors are deleted or
//!   blanked. The rows of runs stay with their token counts, so erasing cannot give a budget back.
//! - Agents and workflows they never published are deleted; published ones stay for the workspace, owned by "erased".
//! - Every other place that names them names "erased".
//! - The audit trail is not rewritten: it is the record of who did what, and rewriting it would break its chain.

use sqlx::{AssertSqlSafe, Row};

use crate::{Db, DbError, audit, clock::now_ms, threads::STALE_MS};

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

/// A conversation's content. Each statement takes the workspace and the person.
const CONVERSATIONS: [&str; 4] = [
    "DELETE FROM run_events WHERE run_id IN (SELECT r.id FROM runs r JOIN threads t ON t.id = r.thread_id WHERE t.workspace = $1 AND t.owner = $2)",
    "DELETE FROM messages WHERE thread_id IN (SELECT id FROM threads WHERE workspace = $1 AND owner = $2)",
    "UPDATE runs SET failure = '' WHERE thread_id IN (SELECT id FROM threads WHERE workspace = $1 AND owner = $2)",
    "UPDATE threads SET title = '', owner = 'erased' WHERE workspace = $1 AND owner = $2",
];

/// What they typed or decided in workflow runs, and their messages on topics.
const WORKFLOW_RUNS: [&str; 5] = [
    "UPDATE workflow_steps SET output = '', error = '' WHERE run_id IN (SELECT id FROM workflow_runs WHERE workspace = $1 AND started_by = $2)",
    "UPDATE workflow_steps SET output = '', error = '', decided_by = 'erased' WHERE decided_by = $2 AND run_id IN (SELECT id FROM workflow_runs WHERE workspace = $1)",
    "UPDATE workflow_runs SET input = 'null', started_by = 'erased' WHERE workspace = $1 AND started_by = $2",
    "UPDATE mailbox SET body = 'null', state = CASE WHEN state = 'done' THEN state ELSE 'dead' END, from_actor = 'user/erased' WHERE workspace = $1 AND from_actor = 'user/' || $2",
    "UPDATE subscriptions SET created_by = 'erased' WHERE workspace = $1 AND created_by = $2",
];

/// What they never shared with the workspace.
const UNPUBLISHED: [&str; 3] = [
    "DELETE FROM agents WHERE workspace = $1 AND owner = $2 AND published_version = 0",
    "DELETE FROM skills WHERE workspace = $1 AND owner = $2 AND published_version = 0",
    "DELETE FROM workflows WHERE workspace = $1 AND owner = $2 AND published_version = 0",
];

/// Where their name stays on something the workspace keeps.
const NAMES: [&str; 15] = [
    "DELETE FROM installs WHERE workspace = $1 AND owner = $2",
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
    "UPDATE import_jobs SET owner = 'erased' WHERE owner = $2 AND collection_id IN (SELECT id FROM collections WHERE workspace = $1)",
    "UPDATE budget_limits SET set_by = 'erased' WHERE workspace = $1 AND set_by = $2",
    "UPDATE workflow_identities SET set_by = 'erased' WHERE workspace = $1 AND set_by = $2",
];

impl Eraser {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Erases `person` from `workspace`, asked for by `by`.
    pub async fn erase(&self, workspace: &str, person: &str, by: &str) -> Result<Erasure, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        // A run still going would write after the erase: tell it to stop and come back.
        let stopping = sqlx::query("UPDATE runs SET cancel_requested = 1 WHERE state = 'running' AND heartbeat_ms >= $3 AND thread_id IN (SELECT id FROM threads WHERE workspace = $1 AND owner = $2)")
            .bind(workspace)
            .bind(person)
            .bind(now - STALE_MS)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let workflows_going: i64 = sqlx::query("SELECT CAST(COUNT(*) AS BIGINT) AS n FROM workflow_runs WHERE workspace = $1 AND started_by = $2 AND state = 'running'")
            .bind(workspace)
            .bind(person)
            .fetch_one(&mut *tx)
            .await?
            .try_get("n")?;
        if stopping > 0 || workflows_going > 0 {
            sqlx::query("UPDATE workflow_steps SET state = 'skipped', lease_until = 0, updated_ms = $3 WHERE state IN ('pending', 'running', 'awaiting_approval') AND run_id IN (SELECT id FROM workflow_runs WHERE workspace = $1 AND started_by = $2 AND state = 'running')")
                .bind(workspace)
                .bind(person)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE workflow_runs SET state = 'cancelled', finished_ms = $3 WHERE workspace = $1 AND started_by = $2 AND state = 'running'")
                .bind(workspace)
                .bind(person)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        if stopping > 0 {
            audit::record(&mut tx, now, by, "person.erase.stopping", person, "").await?;
            tx.commit().await?;
            return Ok(Erasure::Busy);
        }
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
            conversations: count(&mut tx, "SELECT CAST(COUNT(*) AS BIGINT) AS n FROM threads WHERE workspace = $1 AND owner = $2").await?,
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
