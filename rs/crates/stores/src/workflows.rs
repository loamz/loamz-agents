//! Workflows and their runs. Every change is one transaction with its audit entry; a step is taken by compare-and-set with a lease.

use sqlx::Row;

use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub id: String,
    pub workspace: String,
    pub owner: String,
    pub name: String,
    pub published_version: i64,
    pub latest_version: i64,
    pub created_ms: i64,
    pub updated_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowVersion {
    pub workflow_id: String,
    pub version: i64,
    /// The definition as JSON text (the pure `workflows` crate reads it).
    pub definition: String,
    pub created_by: String,
    pub created_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub version: i64,
    pub workspace: String,
    pub started_by: String,
    pub definition: String,
    pub input: String,
    pub state: String,
    pub created_ms: i64,
    pub finished_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepRow {
    pub step_id: String,
    pub state: String,
    pub output: String,
    pub error: String,
    pub attempt: i64,
    pub decided_by: String,
}

/// A step waiting for a person to decide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub run_id: String,
    pub workflow_name: String,
    pub step_id: String,
    pub started_by: String,
    pub created_ms: i64,
}

/// A step that has been tried this many times and still fails is given up on.
pub const MAX_ATTEMPTS: i64 = 3;

#[derive(Clone)]
pub struct Workflows {
    db: Db,
}

const WORKFLOW: &str = "w.id, w.workspace, w.owner, w.name, w.published_version, w.created_ms, w.updated_ms, COALESCE((SELECT MAX(version) FROM workflow_versions v WHERE v.workflow_id = w.id), 0) AS latest";

fn workflow_of(r: &sqlx::any::AnyRow) -> Result<Workflow, DbError> {
    Ok(Workflow {
        id: r.try_get("id")?,
        workspace: r.try_get("workspace")?,
        owner: r.try_get("owner")?,
        name: r.try_get("name")?,
        published_version: r.try_get("published_version")?,
        latest_version: r.try_get("latest")?,
        created_ms: r.try_get("created_ms")?,
        updated_ms: r.try_get("updated_ms")?,
    })
}

const RUN: &str = "id, workflow_id, workflow_name, version, workspace, started_by, definition, input, state, created_ms, finished_ms";

fn run_of(r: &sqlx::any::AnyRow) -> Result<Run, DbError> {
    Ok(Run {
        id: r.try_get("id")?,
        workflow_id: r.try_get("workflow_id")?,
        workflow_name: r.try_get("workflow_name")?,
        version: r.try_get("version")?,
        workspace: r.try_get("workspace")?,
        started_by: r.try_get("started_by")?,
        definition: r.try_get("definition")?,
        input: r.try_get("input")?,
        state: r.try_get("state")?,
        created_ms: r.try_get("created_ms")?,
        finished_ms: r.try_get("finished_ms")?,
    })
}

impl Workflows {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Makes a workflow with its first version; `None` when the name is taken in the workspace.
    pub async fn create(
        &self,
        workspace: &str,
        owner: &str,
        name: &str,
        definition: &str,
    ) -> Result<Option<Workflow>, DbError> {
        let taken: i64 =
            sqlx::query("SELECT COUNT(*) AS n FROM workflows WHERE workspace = $1 AND name = $2")
                .bind(workspace)
                .bind(name)
                .fetch_one(self.db.pool())
                .await?
                .try_get("n")?;
        if taken > 0 {
            return Ok(None);
        }
        let (id, now) = (new_id(), now_ms());
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("INSERT INTO workflows (id, workspace, owner, name, published_version, created_ms, updated_ms) VALUES ($1, $2, $3, $4, 0, $5, $5)")
            .bind(&id)
            .bind(workspace)
            .bind(owner)
            .bind(name)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        insert_version(&mut tx, &id, 1, definition, owner, now).await?;
        audit::record(&mut tx, workspace, now, owner, "workflow.create", &id, name).await?;
        tx.commit().await?;
        self.get(workspace, &id).await
    }

    pub async fn list(&self, workspace: &str, person: &str) -> Result<Vec<Workflow>, DbError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {WORKFLOW} FROM workflows w WHERE w.workspace = $1 AND (w.owner = $2 OR w.published_version > 0) ORDER BY w.name")))
            .bind(workspace)
            .bind(person)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter().map(workflow_of).collect()
    }

    pub async fn get(&self, workspace: &str, id: &str) -> Result<Option<Workflow>, DbError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {WORKFLOW} FROM workflows w WHERE w.workspace = $1 AND w.id = $2"
        )))
        .bind(workspace)
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?;
        row.as_ref().map(workflow_of).transpose()
    }

    pub async fn version(
        &self,
        workflow_id: &str,
        version: i64,
    ) -> Result<Option<WorkflowVersion>, DbError> {
        let row = sqlx::query("SELECT workflow_id, version, definition, created_by, created_ms FROM workflow_versions WHERE workflow_id = $1 AND version = $2")
            .bind(workflow_id)
            .bind(version)
            .fetch_optional(self.db.pool())
            .await?;
        row.map(|r| {
            Ok(WorkflowVersion {
                workflow_id: r.try_get("workflow_id")?,
                version: r.try_get("version")?,
                definition: r.try_get("definition")?,
                created_by: r.try_get("created_by")?,
                created_ms: r.try_get("created_ms")?,
            })
        })
        .transpose()
    }

    pub async fn add_version(
        &self,
        w: &Workflow,
        definition: &str,
        by: &str,
    ) -> Result<i64, DbError> {
        let (now, next) = (now_ms(), w.latest_version + 1);
        let mut tx = self.db.pool().begin().await?;
        insert_version(&mut tx, &w.id, next, definition, by, now).await?;
        sqlx::query("UPDATE workflows SET updated_ms = $1 WHERE id = $2")
            .bind(now)
            .bind(&w.id)
            .execute(&mut *tx)
            .await?;
        audit::record(
            &mut tx,
            &w.workspace,
            now,
            by,
            "workflow.version",
            &w.id,
            &next.to_string(),
        )
        .await?;
        tx.commit().await?;
        Ok(next)
    }

    pub async fn publish(&self, w: &Workflow, version: i64, by: &str) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("UPDATE workflows SET published_version = $1, updated_ms = $2 WHERE id = $3")
            .bind(version)
            .bind(now)
            .bind(&w.id)
            .execute(&mut *tx)
            .await?;
        let action = if version == 0 {
            "workflow.unpublish"
        } else {
            "workflow.publish"
        };
        audit::record(
            &mut tx,
            &w.workspace,
            now,
            by,
            action,
            &w.id,
            &version.to_string(),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn delete(&self, w: &Workflow, by: &str) -> Result<(), DbError> {
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("DELETE FROM workflows WHERE id = $1")
            .bind(&w.id)
            .execute(&mut *tx)
            .await?;
        audit::record(
            &mut tx,
            &w.workspace,
            now_ms(),
            by,
            "workflow.delete",
            &w.id,
            &w.name,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Starts a run: it keeps a copy of the definition, and every step starts pending.
    pub async fn start_run(
        &self,
        w: &Workflow,
        version: i64,
        definition: &str,
        step_ids: &[String],
        person: &str,
        input: &str,
    ) -> Result<String, DbError> {
        let (id, now) = (new_id(), now_ms());
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("INSERT INTO workflow_runs (id, workflow_id, workflow_name, version, workspace, started_by, definition, input, state, created_ms, finished_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'running', $9, 0)")
            .bind(&id)
            .bind(&w.id)
            .bind(&w.name)
            .bind(version)
            .bind(&w.workspace)
            .bind(person)
            .bind(definition)
            .bind(input)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        for step in step_ids {
            sqlx::query("INSERT INTO workflow_steps (run_id, step_id, state, output, error, attempt, lease_until, decided_by, updated_ms) VALUES ($1, $2, 'pending', '', '', 0, 0, '', $3)")
                .bind(&id)
                .bind(step)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        audit::record(
            &mut tx,
            &w.workspace,
            now,
            person,
            "workflow.run",
            &id,
            &w.id,
        )
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn runs(
        &self,
        workspace: &str,
        person: &str,
        limit: i64,
    ) -> Result<Vec<Run>, DbError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {RUN} FROM workflow_runs WHERE workspace = $1 AND started_by = $2 ORDER BY created_ms DESC, id LIMIT $3")))
            .bind(workspace)
            .bind(person)
            .bind(limit)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter().map(run_of).collect()
    }

    /// A run, if it is the person's (they started it, or they own its workflow).
    pub async fn run(
        &self,
        workspace: &str,
        person: &str,
        id: &str,
    ) -> Result<Option<Run>, DbError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {RUN} FROM workflow_runs WHERE workspace = $1 AND id = $2 AND (started_by = $3 OR workflow_id IN (SELECT id FROM workflows WHERE owner = $3))")))
            .bind(workspace)
            .bind(id)
            .bind(person)
            .fetch_optional(self.db.pool())
            .await?;
        row.as_ref().map(run_of).transpose()
    }

    pub async fn steps(&self, run_id: &str) -> Result<Vec<StepRow>, DbError> {
        let rows = sqlx::query("SELECT step_id, state, output, error, attempt, decided_by FROM workflow_steps WHERE run_id = $1 ORDER BY step_id").bind(run_id).fetch_all(self.db.pool()).await?;
        rows.iter()
            .map(|r| {
                Ok(StepRow {
                    step_id: r.try_get("step_id")?,
                    state: r.try_get("state")?,
                    output: r.try_get("output")?,
                    error: r.try_get("error")?,
                    attempt: r.try_get("attempt")?,
                    decided_by: r.try_get("decided_by")?,
                })
            })
            .collect()
    }

    /// The runs that are still going, whichever workspace.
    pub async fn active_runs(&self) -> Result<Vec<Run>, DbError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {RUN} FROM workflow_runs WHERE state = 'running' ORDER BY created_ms"
        )))
        .fetch_all(self.db.pool())
        .await?;
        rows.iter().map(run_of).collect()
    }

    /// Takes a pending step for `lease_ms`: `true` if this caller got it, `false` if another did or it is no longer pending.
    pub async fn claim(&self, run_id: &str, step_id: &str, lease_ms: i64) -> Result<bool, DbError> {
        let now = now_ms();
        let done = sqlx::query("UPDATE workflow_steps SET state = 'running', attempt = attempt + 1, lease_until = $1, updated_ms = $2 WHERE run_id = $3 AND step_id = $4 AND state = 'pending'")
            .bind(now + lease_ms)
            .bind(now)
            .bind(run_id)
            .bind(step_id)
            .execute(self.db.pool())
            .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Says the server working on a step is alive.
    pub async fn extend(&self, run_id: &str, step_id: &str, lease_ms: i64) -> Result<(), DbError> {
        sqlx::query("UPDATE workflow_steps SET lease_until = $1 WHERE run_id = $2 AND step_id = $3 AND state = 'running'").bind(now_ms() + lease_ms).bind(run_id).bind(step_id).execute(self.db.pool()).await?;
        Ok(())
    }

    /// Steps whose server was lost go back to pending, or fail when they have been tried too often. Returns how many.
    pub async fn reclaim_expired(&self) -> Result<u64, DbError> {
        let now = now_ms();
        let back = sqlx::query("UPDATE workflow_steps SET state = 'pending', lease_until = 0, updated_ms = $1 WHERE state = 'running' AND lease_until < $1 AND attempt < $2").bind(now).bind(MAX_ATTEMPTS).execute(self.db.pool()).await?;
        let gave_up = sqlx::query("UPDATE workflow_steps SET state = 'failed', error = 'the step was lost with its server too many times', updated_ms = $1 WHERE state = 'running' AND lease_until < $1 AND attempt >= $2").bind(now).bind(MAX_ATTEMPTS).execute(self.db.pool()).await?;
        Ok(back.rows_affected() + gave_up.rows_affected())
    }

    /// A step that waits for a person.
    pub async fn await_approval(&self, run: &Run, step_id: &str) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("UPDATE workflow_steps SET state = 'awaiting_approval', lease_until = 0, updated_ms = $1 WHERE run_id = $2 AND step_id = $3 AND state = 'running'").bind(now).bind(&run.id).bind(step_id).execute(&mut *tx).await?;
        audit::record(
            &mut tx,
            &run.workspace,
            now,
            "system",
            "workflow.await",
            &run.id,
            step_id,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Ends a step that was running: its output, or why it failed.
    pub async fn finish_step(
        &self,
        run: &Run,
        step_id: &str,
        result: Result<&str, &str>,
        tokens: i64,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let (state, output, error) = match result {
            Ok(o) => ("succeeded", o, ""),
            Err(e) => ("failed", "", e),
        };
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("UPDATE workflow_steps SET state = $1, output = $2, error = $3, lease_until = 0, updated_ms = $4, tokens = $5 WHERE run_id = $6 AND step_id = $7 AND state = 'running'").bind(state).bind(output).bind(error).bind(now).bind(tokens).bind(&run.id).bind(step_id).execute(&mut *tx).await?;
        audit::record(
            &mut tx,
            &run.workspace,
            now,
            "system",
            &format!("workflow.step.{state}"),
            &run.id,
            step_id,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// A person's decision on a step that waits. `false` when the step was not waiting.
    pub async fn decide(
        &self,
        run: &Run,
        step_id: &str,
        person: &str,
        approve: bool,
        comment: &str,
    ) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        let (state, error) = if approve {
            ("succeeded", String::new())
        } else {
            ("failed", format!("refused: {comment}"))
        };
        let done = sqlx::query("UPDATE workflow_steps SET state = $1, output = $2, error = $3, decided_by = $4, updated_ms = $5 WHERE run_id = $6 AND step_id = $7 AND state = 'awaiting_approval'")
            .bind(state)
            .bind(if approve { comment } else { "" })
            .bind(error)
            .bind(person)
            .bind(now)
            .bind(&run.id)
            .bind(step_id)
            .execute(&mut *tx)
            .await?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        let action = if approve {
            "workflow.approve"
        } else {
            "workflow.refuse"
        };
        audit::record(
            &mut tx,
            &run.workspace,
            now,
            person,
            action,
            &run.id,
            step_id,
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Marks pending steps that can never run.
    pub async fn skip(&self, run_id: &str, step_ids: &[String]) -> Result<(), DbError> {
        for s in step_ids {
            sqlx::query("UPDATE workflow_steps SET state = 'skipped', updated_ms = $1 WHERE run_id = $2 AND step_id = $3 AND state = 'pending'").bind(now_ms()).bind(run_id).bind(s).execute(self.db.pool()).await?;
        }
        Ok(())
    }

    /// Ends a run (`succeeded` or `failed`), once.
    pub async fn finish_run(&self, run: &Run, state: &str) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        let done = sqlx::query("UPDATE workflow_runs SET state = $1, finished_ms = $2 WHERE id = $3 AND state = 'running'").bind(state).bind(now).bind(&run.id).execute(&mut *tx).await?;
        if done.rows_affected() == 1 {
            audit::record(
                &mut tx,
                &run.workspace,
                now,
                "system",
                &format!("workflow.run.{state}"),
                &run.id,
                &run.workflow_id,
            )
            .await?;
            tx.commit().await?;
        }
        Ok(())
    }

    /// Cancels a run the person may see: its steps that have not ended are skipped, and it ends `cancelled`.
    pub async fn cancel(&self, run: &Run, by: &str) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        let done = sqlx::query("UPDATE workflow_runs SET state = 'cancelled', finished_ms = $1 WHERE id = $2 AND state = 'running'").bind(now).bind(&run.id).execute(&mut *tx).await?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query("UPDATE workflow_steps SET state = 'skipped', lease_until = 0, updated_ms = $1 WHERE run_id = $2 AND state IN ('pending', 'running', 'awaiting_approval')").bind(now).bind(&run.id).execute(&mut *tx).await?;
        audit::record(
            &mut tx,
            &run.workspace,
            now,
            by,
            "workflow.cancel",
            &run.id,
            &run.workflow_id,
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Steps waiting for this person to decide: in runs they started or in workflows they own.
    pub async fn waiting_for(
        &self,
        workspace: &str,
        person: &str,
    ) -> Result<Vec<Waiting>, DbError> {
        let rows = sqlx::query("SELECT r.id AS run_id, r.workflow_name, s.step_id, r.started_by, s.updated_ms FROM workflow_steps s JOIN workflow_runs r ON r.id = s.run_id WHERE r.workspace = $1 AND r.state = 'running' AND s.state = 'awaiting_approval' AND (r.started_by = $2 OR EXISTS (SELECT 1 FROM workflows w WHERE w.id = r.workflow_id AND w.owner = $2)) ORDER BY s.updated_ms")
            .bind(workspace)
            .bind(person)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter()
            .map(|r| {
                Ok(Waiting {
                    run_id: r.try_get("run_id")?,
                    workflow_name: r.try_get("workflow_name")?,
                    step_id: r.try_get("step_id")?,
                    started_by: r.try_get("started_by")?,
                    created_ms: r.try_get("updated_ms")?,
                })
            })
            .collect()
    }
}

async fn insert_version(
    tx: &mut sqlx::Transaction<'_, sqlx::Any>,
    workflow_id: &str,
    version: i64,
    definition: &str,
    by: &str,
    now: i64,
) -> Result<(), DbError> {
    sqlx::query("INSERT INTO workflow_versions (workflow_id, version, definition, created_by, created_ms) VALUES ($1, $2, $3, $4, $5)").bind(workflow_id).bind(version).bind(definition).bind(by).bind(now).execute(&mut **tx).await?;
    Ok(())
}
