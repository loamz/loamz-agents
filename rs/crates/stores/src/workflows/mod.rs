//! Workflows, their versions and what starts them. What a run does is in `runs` and `steps`.

mod runs;
mod steps;

use std::collections::BTreeSet;

use loamz_agents_kernel::Topic;
use sqlx::Row;

pub use runs::{Run, StepRow};
pub(crate) use runs::{insert_run, stop_runs_started_by};
pub(crate) use steps::{apply_step_decision, resume_step, step_session_ended};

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
        let (id, now) = (new_id(), now_ms());
        let mut tx = self.db.change(workspace).await?;
        // Looked at under the workspace's lock, so two people cannot both find the name free.
        let taken: i64 =
            sqlx::query("SELECT COUNT(*) AS n FROM workflows WHERE workspace = $1 AND name = $2")
                .bind(workspace)
                .bind(name)
                .fetch_one(&mut *tx)
                .await?
                .try_get("n")?;
        if taken > 0 {
            return Ok(None);
        }
        sqlx::query("INSERT INTO workflows (id, workspace, owner, name, published_version, created_ms, updated_ms) VALUES ($1, $2, $3, $4, 0, $5, $5)")
            .bind(&id)
            .bind(workspace)
            .bind(owner)
            .bind(name)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        insert_version(&mut tx, &id, 1, definition, owner, now).await?;
        audit::record(&mut tx, now, owner, "workflow.create", &id, name).await?;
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
        let now = now_ms();
        let mut tx = self.db.change(&w.workspace).await?;
        // The next number is read under the lock: what the caller saw may be old.
        let next: i64 = sqlx::query(
            "SELECT COALESCE(MAX(version), 0) + 1 AS n FROM workflow_versions WHERE workflow_id = $1",
        )
        .bind(&w.id)
        .fetch_one(&mut *tx)
        .await?
        .try_get("n")?;
        insert_version(&mut tx, &w.id, next, definition, by, now).await?;
        sqlx::query("UPDATE workflows SET updated_ms = $1 WHERE id = $2")
            .bind(now)
            .bind(&w.id)
            .execute(&mut *tx)
            .await?;
        audit::record(
            &mut tx,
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
        let mut tx = self.db.change(&w.workspace).await?;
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
        audit::record(&mut tx, now, by, action, &w.id, &version.to_string()).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn delete(&self, w: &Workflow, by: &str) -> Result<(), DbError> {
        let mut tx = self.db.change(&w.workspace).await?;
        sqlx::query("DELETE FROM workflows WHERE id = $1")
            .bind(&w.id)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now_ms(), by, "workflow.delete", &w.id, &w.name).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The topics whose events start the workflow, by name.
    pub async fn topics(&self, workflow: &str) -> Result<Vec<String>, DbError> {
        sqlx::query("SELECT topic FROM triggers WHERE workflow_id = $1 ORDER BY topic")
            .bind(workflow)
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|row| Ok(row.try_get("topic")?))
            .collect()
    }

    /// Sets which topics start the workflow, and no others.
    pub async fn listen(&self, w: &Workflow, topics: &[Topic], by: &str) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.change(&w.workspace).await?;
        sqlx::query("DELETE FROM triggers WHERE workflow_id = $1")
            .bind(&w.id)
            .execute(&mut *tx)
            .await?;
        let topics: BTreeSet<&str> = topics.iter().map(Topic::name).collect();
        for topic in &topics {
            sqlx::query("INSERT INTO triggers (id, workspace, workflow_id, topic, cron, zone, body, created_by, created_ms) VALUES ($1, $2, $3, $4, '', '', '', $5, $6)")
                .bind(new_id())
                .bind(&w.workspace)
                .bind(&w.id)
                .bind(*topic)
                .bind(by)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        let detail = topics.into_iter().collect::<Vec<_>>().join(",");
        audit::record(&mut tx, now, by, "workflow.listen", &w.id, &detail).await?;
        tx.commit().await?;
        Ok(())
    }
}

async fn insert_version(
    tx: &mut sqlx::AnyConnection,
    workflow_id: &str,
    version: i64,
    definition: &str,
    by: &str,
    now: i64,
) -> Result<(), DbError> {
    sqlx::query("INSERT INTO workflow_versions (workflow_id, version, definition, created_by, created_ms) VALUES ($1, $2, $3, $4, $5)").bind(workflow_id).bind(version).bind(definition).bind(by).bind(now).execute(&mut *tx).await?;
    Ok(())
}
