//! Who gets a task. A row is taken by changing it, so two servers that want the same one cannot both have it, and the database
//! itself refuses a second running task in a line. Rows are picked in a step of their own (`MATERIALIZED`): `PostgreSQL` may run a
//! plain subquery once for each row it looks at, and would then take more than the limit.

use loamz_agents_runtime::{Abandoned, Due, Kind, Lane, Owned, Task};
use sqlx::{AssertSqlSafe, Row, any::AnyRow};

use super::LEASE_MS;
use crate::Db;

/// How long a person may be away before what needs their sign-in is closed.
const AWAY_MS: i64 = 10 * 60 * 1000;
/// How long a person waits for a place.
const PATIENCE_MS: i64 = 60 * 1000;

const TASK: &str = "id, generation, workspace, kind, subject, person, pinned, lost";

fn task(row: &AnyRow) -> Result<Task, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    Ok(Task {
        owned: Owned {
            id: row.try_get("id")?,
            generation: row.try_get("generation")?,
        },
        workspace: row.try_get("workspace")?,
        kind: Kind::parse(&kind)
            .ok_or_else(|| sqlx::Error::Decode(format!("task kind {kind}").into()))?,
        subject: row.try_get("subject")?,
        person: row.try_get("person")?,
        pinned: row.try_get("pinned")?,
        lost: row.try_get("lost")?,
    })
}

/// What a server changes in a row to have it.
fn mine(now: &str) -> String {
    format!(
        "state = 'running', generation = generation + 1, server = $1, lease_ms = {now} + {LEASE_MS}, \
         started_ms = CASE WHEN started_ms = 0 THEN {now} ELSE started_ms END"
    )
}

/// Nothing, when two servers met on a line and the other was first: there is another look soon.
fn unless_taken(rows: Result<Vec<AnyRow>, sqlx::Error>) -> Result<Vec<Task>, sqlx::Error> {
    match rows {
        Ok(rows) => rows.iter().map(task).collect(),
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Ok(vec![]),
        Err(error) => Err(error),
    }
}

fn count(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

/// Goes from workspace to workspace along the index, so it costs one step for each, however many tasks a workspace has.
pub(super) async fn due(db: &Db, lane: Lane) -> Result<Due, sqlx::Error> {
    let rows = sqlx::query(AssertSqlSafe(format!(
        "WITH RECURSIVE w (name) AS ( \
           SELECT MIN(workspace) FROM tasks WHERE state = 'queued' AND lane = $1 \
           UNION ALL \
           SELECT (SELECT MIN(t.workspace) FROM tasks t WHERE t.state = 'queued' AND t.lane = $1 AND t.workspace > w.name) FROM w WHERE w.name IS NOT NULL \
         ) SELECT w.name AS workspace, {} AS now_ms, \
         (SELECT MIN(t.due_ms) FROM tasks t WHERE t.state = 'queued' AND t.lane = $1 AND t.workspace = w.name) AS due_ms \
         FROM w WHERE w.name IS NOT NULL",
        db.engine.now()
    )))
    .bind(lane.as_str())
    .fetch_all(db.pool())
    .await?;
    let mut due = Due::default();
    for row in &rows {
        due.now_ms = row.try_get("now_ms")?;
        due.workspaces
            .push((row.try_get("workspace")?, row.try_get("due_ms")?));
    }
    Ok(due)
}

pub(super) async fn queued(
    db: &Db,
    server: &str,
    lane: Lane,
    workspace: &str,
    limit: usize,
) -> Result<Vec<Task>, sqlx::Error> {
    let now = db.engine.now();
    unless_taken(
        sqlx::query(AssertSqlSafe(format!(
            "WITH picked AS MATERIALIZED ( \
               SELECT t.id FROM tasks t WHERE t.state = 'queued' AND t.lane = $2 AND t.workspace = $3 AND t.due_ms <= {now} \
               AND (t.bound = '' OR t.bound = $1) \
               AND NOT EXISTS (SELECT 1 FROM tasks r WHERE r.line = t.line AND r.state = 'running') \
               ORDER BY t.due_ms, t.id LIMIT $4 {}) \
             UPDATE tasks SET {} WHERE state = 'queued' AND id IN (SELECT id FROM picked) RETURNING {TASK}",
            db.engine.skip_locked(),
            mine(now)
        )))
        .bind(server)
        .bind(lane.as_str())
        .bind(workspace)
        .bind(count(limit))
        .fetch_all(db.pool())
        .await,
    )
}

/// A lease of zero was given up by its server; any other that is over means the server was lost.
pub(super) async fn lost(
    db: &Db,
    server: &str,
    lane: Lane,
    limit: usize,
) -> Result<Vec<Task>, sqlx::Error> {
    let now = db.engine.now();
    sqlx::query(AssertSqlSafe(format!(
        "WITH picked AS MATERIALIZED ( \
           SELECT t.id FROM tasks t WHERE t.state = 'running' AND t.lease_ms <= {now} AND t.lane = $2 AND (t.bound = '' OR t.bound = $1) \
           ORDER BY t.lease_ms, t.id LIMIT $3 {}) \
         UPDATE tasks SET lost = lost + CASE WHEN lease_ms > 0 THEN 1 ELSE 0 END, {} \
         WHERE state = 'running' AND lease_ms <= {now} AND id IN (SELECT id FROM picked) RETURNING {TASK}",
        db.engine.skip_locked(),
        mine(now)
    )))
    .bind(server)
    .bind(lane.as_str())
    .bind(count(limit))
    .fetch_all(db.pool())
    .await?
    .iter()
    .map(task)
    .collect()
}

pub(super) async fn abandoned(
    db: &Db,
    server: &str,
) -> Result<Vec<(Task, Abandoned)>, sqlx::Error> {
    let now = db.engine.now();
    let mut found = Vec::new();
    // A person asked this server and it is still too busy. What waits behind a running task of its own line is not waiting for a place.
    let busy = sqlx::query(AssertSqlSafe(format!(
        "UPDATE tasks SET {} WHERE state = 'queued' AND id IN ( \
           SELECT t.id FROM tasks t WHERE t.state = 'queued' AND t.lane = 'chat' AND t.bound = $1 AND t.due_ms < {now} - {PATIENCE_MS} \
           AND NOT EXISTS (SELECT 1 FROM tasks r WHERE r.line = t.line AND r.state = 'running')) RETURNING {TASK}",
        mine(now)
    )))
    .bind(server)
    .fetch_all(db.pool())
    .await;
    for task in unless_taken(busy)? {
        found.push((task, Abandoned::NoPlace));
    }
    // The server that had the sign-in is gone, and the person has not come to another one.
    let alone = sqlx::query(AssertSqlSafe(format!(
        "UPDATE tasks SET {} WHERE id IN ( \
           SELECT t.id FROM tasks t WHERE t.bound <> '' \
           AND ((t.state = 'queued' AND t.due_ms < {now} - {AWAY_MS} AND NOT EXISTS (SELECT 1 FROM tasks r WHERE r.line = t.line AND r.state = 'running')) \
             OR (t.state = 'running' AND t.lease_ms < {now} - {AWAY_MS})) \
           AND NOT EXISTS (SELECT 1 FROM servers s WHERE s.id = t.bound AND s.seen_ms > {now} - {AWAY_MS})) \
         AND ((state = 'queued') OR (state = 'running' AND lease_ms < {now} - {AWAY_MS})) RETURNING {TASK}",
        mine(now)
    )))
    .bind(server)
    .fetch_all(db.pool())
    .await;
    for task in unless_taken(alone)? {
        found.push((task, Abandoned::NobodyBack));
    }
    sqlx::query(AssertSqlSafe(format!(
        "DELETE FROM servers WHERE seen_ms < {now} - {AWAY_MS}"
    )))
    .execute(db.pool())
    .await?;
    Ok(found)
}
