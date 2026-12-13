//! Something happened: whoever listens to its topic hears of it, agents in their sessions and workflows by a run. An event is kept once,
//! and everything it starts is written in the same transaction, so it is heard by all or by nobody.

use loamz_agents_kernel::{Cause, Topic};
use loamz_agents_runtime::Lane;
use sqlx::{AssertSqlSafe, Row};

use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
    db::Change,
    sessions::{MAX_WAITING, Wake, put, turn},
    tasks::queue,
    workflows::{self, Workflow, WorkflowVersion},
};

/// What one event may carry, in bytes.
pub const MAX_BODY: usize = 64 * 1024;
/// The most turns that may be queued in a workspace before events are refused.
const MAX_QUEUED: i64 = 10_000;

#[derive(Clone, Copy, Debug)]
pub struct NewEvent<'a> {
    pub topic: &'a Topic,
    /// The publisher's own id for it, so sending it again is harmless.
    pub id: &'a str,
    /// What happened, as JSON.
    pub body: &'a str,
    /// The person who says so; nothing when it is a system.
    pub person: Option<&'a str>,
}

/// What became of an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublishResult {
    /// Its id here, and how many heard it.
    Delivered(String, usize),
    /// It was sent before, and has this id.
    Duplicate(String),
    /// Too much is waiting; nobody heard it, so it can be sent again later.
    WorkspaceOverloaded,
}

#[derive(Clone)]
pub struct Events {
    db: Db,
}

impl Events {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn publish(
        &self,
        workspace: &str,
        event: &NewEvent<'_>,
    ) -> Result<PublishResult, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let published = publish(&self.db, &mut tx, event).await?;
        if let PublishResult::Delivered(id, heard) = &published {
            let by = event.person.unwrap_or("system");
            let detail = format!("{}, {heard} listeners", event.topic.name());
            audit::record(&mut tx, now_ms(), by, "topic.publish", id, &detail).await?;
        }
        if published != PublishResult::WorkspaceOverloaded {
            tx.commit().await?;
        }
        Ok(published)
    }
}

/// Keeps an event and tells everyone who listens. When this says `WorkspaceOverloaded`, the change must not be committed.
pub(crate) async fn publish(
    db: &Db,
    tx: &mut Change,
    event: &NewEvent<'_>,
) -> Result<PublishResult, DbError> {
    let workspace = tx.workspace().to_owned();
    let topic = event.topic.name();
    let queued: i64 = sqlx::query("SELECT COUNT(*) AS n FROM (SELECT 1 AS one FROM tasks WHERE state = 'queued' AND lane = $1 AND workspace = $2 LIMIT $3) AS q")
        .bind(Lane::Background.as_str())
        .bind(&workspace)
        .bind(MAX_QUEUED)
        .fetch_one(&mut **tx)
        .await?
        .try_get("n")?;
    if queued >= MAX_QUEUED {
        return Ok(PublishResult::WorkspaceOverloaded);
    }
    let (id, now) = (new_id(), db.engine.now());
    let added = sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO events (id, workspace, topic, origin, body, sender, created_ms) VALUES ($1, $2, $3, $4, $5, $6, {now}) ON CONFLICT (workspace, topic, origin) DO NOTHING"
    )))
    .bind(&id)
    .bind(&workspace)
    .bind(topic)
    .bind(event.id)
    .bind(event.body)
    .bind(event.person.unwrap_or_default())
    .execute(&mut **tx)
    .await?;
    if added.rows_affected() == 0 {
        let row = sqlx::query(
            "SELECT id FROM events WHERE workspace = $1 AND topic = $2 AND origin = $3",
        )
        .bind(&workspace)
        .bind(topic)
        .bind(event.id)
        .fetch_one(&mut **tx)
        .await?;
        return Ok(PublishResult::Duplicate(row.try_get("id")?));
    }
    let Some(agents) = wake_agents(db, tx, topic, &id).await? else {
        return Ok(PublishResult::WorkspaceOverloaded);
    };
    let runs = start_workflows(db, tx, event).await?;
    Ok(PublishResult::Delivered(id, agents + runs))
}

/// How many sessions were woken, or nothing when too much waits in one of them.
async fn wake_agents(
    db: &Db,
    tx: &mut Change,
    topic: &str,
    event: &str,
) -> Result<Option<usize>, DbError> {
    let workspace = tx.workspace().to_owned();
    let listening = sqlx::query("SELECT DISTINCT t.session_id, (SELECT COUNT(*) FROM wakes w WHERE w.session_id = t.session_id AND w.taken_ms = 0) AS waiting FROM triggers t WHERE t.workspace = $1 AND t.topic = $2 AND t.session_id IS NOT NULL ORDER BY t.session_id")
        .bind(&workspace)
        .bind(topic)
        .fetch_all(&mut **tx)
        .await?;
    let origin = format!("event/{event}");
    for row in &listening {
        let session: String = row.try_get("session_id")?;
        if row.try_get::<i64, _>("waiting")? >= MAX_WAITING {
            return Ok(None);
        }
        let wake = Wake {
            session: &session,
            origin: &origin,
            cause: Cause::Event,
            trigger: "",
            event,
            body: "",
            files: &[],
            due_ms: None,
        };
        put(db.engine, tx, &wake).await?;
        let turn = turn(&workspace, &session, Lane::Background, None, None);
        queue(db, tx, &turn).await?;
    }
    Ok(Some(listening.len()))
}

/// Starts a run of every published workflow that listens, with the event as its input. It is the run of the person who published the event,
/// or else of the workflow's maker.
async fn start_workflows(db: &Db, tx: &mut Change, event: &NewEvent<'_>) -> Result<usize, DbError> {
    let rows = sqlx::query("SELECT w.id, w.workspace, w.owner, w.name, w.published_version, w.created_ms, w.updated_ms, v.definition, v.created_by, v.created_ms AS version_ms FROM workflows w JOIN workflow_versions v ON v.workflow_id = w.id AND v.version = w.published_version WHERE w.id IN (SELECT workflow_id FROM triggers WHERE workspace = $1 AND topic = $2) ORDER BY w.id")
        .bind(tx.workspace().to_owned())
        .bind(event.topic.name())
        .fetch_all(&mut **tx)
        .await?;
    for row in &rows {
        let published: i64 = row.try_get("published_version")?;
        let workflow = Workflow {
            id: row.try_get("id")?,
            workspace: row.try_get("workspace")?,
            owner: row.try_get("owner")?,
            name: row.try_get("name")?,
            published_version: published,
            latest_version: published,
            created_ms: row.try_get("created_ms")?,
            updated_ms: row.try_get("updated_ms")?,
        };
        let version = WorkflowVersion {
            workflow_id: workflow.id.clone(),
            version: published,
            definition: row.try_get("definition")?,
            created_by: row.try_get("created_by")?,
            created_ms: row.try_get("version_ms")?,
        };
        let person = event.person.unwrap_or(&workflow.owner);
        workflows::insert_run(db, tx, &workflow, &version, person, event.body).await?;
    }
    Ok(rows.len())
}
