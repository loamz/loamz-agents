//! Runs of workflows: starting one, looking at it, stopping it. A run keeps its own copy of the definition.

use loamz_agents_workflows::Definition;
use sqlx::{AssertSqlSafe, Row, any::AnyRow};

use super::{Workflow, WorkflowVersion, Workflows, steps};
use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
    db::Change,
};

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
    pub decided_by: String,
}

const RUN: &str = "id, workflow_id, workflow_name, version, workspace, started_by, definition, input, state, created_ms, finished_ms";

fn run_of(r: &AnyRow) -> Result<Run, DbError> {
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

/// A run by its id, inside the change that is made to it.
pub(super) async fn load_run(tx: &mut Change, id: &str) -> Result<Run, DbError> {
    let sql = format!("SELECT {RUN} FROM workflow_runs WHERE id = $1");
    let row = sqlx::query(AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
    run_of(&row)
}

/// Starts a run for `person`, and the steps of it that need no other.
pub(crate) async fn insert_run(
    db: &Db,
    tx: &mut Change,
    workflow: &Workflow,
    version: &WorkflowVersion,
    person: &str,
    input: &str,
) -> Result<String, DbError> {
    let (id, now) = (new_id(), now_ms());
    let definition: Definition = serde_json::from_str(&version.definition)?;
    sqlx::query("INSERT INTO workflow_runs (id, workflow_id, workflow_name, version, workspace, started_by, definition, input, state, created_ms, finished_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'running', $9, 0)")
        .bind(&id)
        .bind(&workflow.id)
        .bind(&workflow.name)
        .bind(version.version)
        .bind(&workflow.workspace)
        .bind(person)
        .bind(&version.definition)
        .bind(input)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    for step in &definition.steps {
        sqlx::query("INSERT INTO workflow_steps (run_id, step_id, state, output, error, decided_by, updated_ms) VALUES ($1, $2, 'pending', '', '', '', $3)")
            .bind(&id)
            .bind(&step.id)
            .bind(now)
            .execute(&mut **tx)
            .await?;
    }
    audit::record(tx, now, person, "workflow.run", &id, &workflow.id).await?;
    steps::advance(db, tx, &id, now).await?;
    Ok(id)
}

/// Ends every run that a person started and that is still going, with the questions and steps of it. Their tasks are stopped after that,
/// by `stop_run_tasks`.
pub(crate) async fn stop_runs_started_by(
    tx: &mut Change,
    person: &str,
    now: i64,
) -> Result<Vec<String>, DbError> {
    let rows = sqlx::query("SELECT id FROM workflow_runs WHERE workspace = $1 AND started_by = $2 AND state = 'running'")
        .bind(tx.workspace().to_owned())
        .bind(person)
        .fetch_all(&mut **tx)
        .await?;
    let mut stopped = Vec::new();
    for row in &rows {
        let id: String = row.try_get("id")?;
        stop_run(tx, &id, now).await?;
        stopped.push(id);
    }
    Ok(stopped)
}

/// Ends a run where it is: nothing of it starts after this. `false` when it was over.
async fn stop_run(tx: &mut Change, run: &str, now: i64) -> Result<bool, DbError> {
    let done = sqlx::query("UPDATE workflow_runs SET state = 'stopped', finished_ms = $1 WHERE id = $2 AND state = 'running'")
        .bind(now)
        .bind(run)
        .execute(&mut **tx)
        .await?;
    if done.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("UPDATE workflow_steps SET state = 'skipped', updated_ms = $1 WHERE run_id = $2 AND state IN ('pending', 'running', 'awaiting_approval')")
        .bind(now)
        .bind(run)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE approvals SET state = 'stopped', decided_ms = $1 WHERE run_id = $2 AND state = 'waiting'")
        .bind(now)
        .bind(run)
        .execute(&mut **tx)
        .await?;
    Ok(true)
}

impl Workflows {
    /// Starts a run of a version for `person`, who gives the input as JSON.
    pub async fn start_run(
        &self,
        workflow: &Workflow,
        version: &WorkflowVersion,
        person: &str,
        input: &str,
    ) -> Result<String, DbError> {
        let mut tx = self.db.change(&workflow.workspace).await?;
        let id = insert_run(&self.db, &mut tx, workflow, version, person, input).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn runs(
        &self,
        workspace: &str,
        person: &str,
        limit: i64,
    ) -> Result<Vec<Run>, DbError> {
        let rows = sqlx::query(AssertSqlSafe(format!("SELECT {RUN} FROM workflow_runs WHERE workspace = $1 AND started_by = $2 ORDER BY created_ms DESC, id LIMIT $3")))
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
        let row = sqlx::query(AssertSqlSafe(format!("SELECT {RUN} FROM workflow_runs WHERE workspace = $1 AND id = $2 AND (started_by = $3 OR workflow_id IN (SELECT id FROM workflows WHERE owner = $3))")))
            .bind(workspace)
            .bind(id)
            .bind(person)
            .fetch_optional(self.db.pool())
            .await?;
        row.as_ref().map(run_of).transpose()
    }

    /// The run in which a session answers a step.
    pub async fn run_of_session(&self, session: &str) -> Result<Option<Run>, DbError> {
        let row = sqlx::query(AssertSqlSafe(format!("SELECT {RUN} FROM workflow_runs WHERE id = (SELECT run_id FROM workflow_steps WHERE session_id = $1)")))
            .bind(session)
            .fetch_optional(self.db.pool())
            .await?;
        row.as_ref().map(run_of).transpose()
    }

    pub async fn steps(&self, run_id: &str) -> Result<Vec<StepRow>, DbError> {
        sqlx::query("SELECT step_id, state, output, error, decided_by FROM workflow_steps WHERE run_id = $1 ORDER BY step_id")
            .bind(run_id)
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|r| {
                Ok(StepRow {
                    step_id: r.try_get("step_id")?,
                    state: r.try_get("state")?,
                    output: r.try_get("output")?,
                    error: r.try_get("error")?,
                    decided_by: r.try_get("decided_by")?,
                })
            })
            .collect()
    }

    /// Stops a run the person may see. `false` when it was over.
    pub async fn stop(&self, run: &Run, by: &str) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(&run.workspace).await?;
        if !stop_run(&mut tx, &run.id, now).await? {
            return Ok(false);
        }
        audit::record(&mut tx, now, by, "workflow.stop", &run.id, &run.workflow_id).await?;
        tx.commit().await?;
        // After the run, not with it: whoever saves a turn holds its task before the workspace, so the other way round the two would wait
        // for each other. Nothing that a turn still saves changes the run.
        self.stop_run_tasks(std::slice::from_ref(&run.id)).await?;
        Ok(true)
    }

    /// Stops what the agents of these runs are still doing.
    pub(crate) async fn stop_run_tasks(&self, runs: &[String]) -> Result<(), DbError> {
        for run in runs {
            let rows = sqlx::query("SELECT t.id, t.workspace FROM tasks t JOIN workflow_steps s ON s.session_id = t.subject WHERE s.run_id = $1 AND s.session_id <> '' AND t.state IN ('queued', 'running')")
                .bind(run)
                .fetch_all(self.db.pool())
                .await?;
            let tasks = crate::tasks::Tasks::new(self.db.clone());
            for row in &rows {
                let (id, workspace): (String, String) =
                    (row.try_get("id")?, row.try_get("workspace")?);
                tasks.ask_to_stop(&workspace, &id).await?;
            }
        }
        Ok(())
    }
}
