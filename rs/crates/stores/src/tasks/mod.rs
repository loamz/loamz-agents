//! Tasks in the database. Whatever a server saves for a task, it first changes the row it holds, by id and generation, in the same
//! transaction: a server that lost the task finds no such row and saves nothing.

mod hold;
mod take;

use async_trait::async_trait;
use loamz_agents_runtime::{
    Abandoned, Beat, Bell, Due, End, Kind, LEASE, Lane, Owned, State, Stopping, Task, TaskError,
    TaskStore,
};
use sqlx::{AnyConnection, AssertSqlSafe, Row};

pub(crate) use hold::{Held, Progress, hold};

#[cfg(feature = "postgres")]
use crate::db::{CHANNEL, Engine, STOP};
use crate::{Db, DbError, clock::new_id, sessions::PAUSED_DUE_MS};

pub(crate) const LEASE_MS: u128 = LEASE.as_millis();

/// Work to be done.
#[derive(Clone, Copy, Debug)]
pub struct NewTask<'a> {
    pub workspace: &'a str,
    pub kind: Kind,
    pub subject: &'a str,
    /// What it must not run beside, or `None` when nothing has to wait for it.
    pub line: Option<&'a str>,
    pub lane: Lane,
    /// Not before this time (the database's clock), or `None` for now.
    pub due_ms: Option<i64>,
    /// Whose sign-in it needs and which server has it; `None` when it acts as a service.
    pub person: Option<(&'a str, &'a str)>,
    pub pinned: &'a str,
}

#[derive(Clone)]
pub struct Tasks {
    db: Db,
    /// Where the other servers reach this one; empty when they do not.
    address: String,
}

pub(crate) fn failed(error: impl Into<DbError>) -> TaskError {
    TaskError::Store(Box::new(error.into()))
}

/// Queues a task. A line has one queued task at most: when there is one already, it keeps its place and comes no later than this one.
/// The turn of an always-on agent that is switched off waits until it is switched on.
pub(crate) async fn queue(
    db: &Db,
    tx: &mut AnyConnection,
    new: &NewTask<'_>,
) -> Result<String, sqlx::Error> {
    let id = new_id();
    let (person, bound) = new.person.unwrap_or_default();
    let now = db.engine.now();
    let row = sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO tasks (id, workspace, kind, subject, line, lane, state, generation, server, lease_ms, due_ms, stop, lost, person, bound, pinned, reason, created_ms, started_ms, finished_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, 'queued', 0, '', 0, \
           CASE WHEN EXISTS (SELECT 1 FROM sessions s WHERE s.id = $4 AND s.paused = 1) THEN {PAUSED_DUE_MS} ELSE COALESCE($7, {now}) END, \
           0, 0, $8, $9, $10, '', {now}, 0, 0) \
         ON CONFLICT (line) WHERE state = 'queued' DO UPDATE SET \
         due_ms = CASE WHEN excluded.due_ms < tasks.due_ms THEN excluded.due_ms ELSE tasks.due_ms END, person = excluded.person, bound = excluded.bound \
         RETURNING id"
    )))
    .bind(&id)
    .bind(new.workspace)
    .bind(new.kind.as_str())
    .bind(new.subject)
    .bind(new.line.unwrap_or(&id))
    .bind(new.lane.as_str())
    .bind(new.due_ms)
    .bind(person)
    .bind(bound)
    .bind(new.pinned)
    .fetch_one(&mut *tx)
    .await?;
    db.ring(tx, new.lane).await?;
    row.try_get("id")
}

/// Ends a task inside the transaction that saves its result. A stop that was asked before wins.
pub(crate) async fn end(
    db: &Db,
    tx: &mut AnyConnection,
    owned: &Owned,
    end: &End,
) -> Result<State, TaskError> {
    let now = db.engine.now();
    let row = sqlx::query(AssertSqlSafe(format!(
        "UPDATE tasks SET state = CASE WHEN stop = 1 THEN 'stopped' ELSE $1 END, reason = $2, lease_ms = 0, finished_ms = {now} \
         WHERE id = $3 AND generation = $4 AND state = 'running' AND lease_ms > {now} RETURNING state, line, lane"
    )))
    .bind(end.state().as_str())
    .bind(end.reason())
    .bind(&owned.id)
    .bind(owned.generation)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?
    .ok_or(TaskError::Lost)?;
    // Whoever waited behind it starts waiting for a place only now.
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE tasks SET due_ms = {now} WHERE line = $1 AND state = 'queued' AND due_ms < {now}"
    )))
    .bind(row.try_get::<String, _>("line").map_err(failed)?)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    if let Some(lane) = Lane::parse(&row.try_get::<String, _>("lane").map_err(failed)?) {
        db.ring(tx, lane).await.map_err(failed)?;
    }
    state(&row).map_err(failed)
}

fn state(row: &sqlx::any::AnyRow) -> Result<State, sqlx::Error> {
    let text: String = row.try_get("state")?;
    State::parse(&text).ok_or_else(|| sqlx::Error::Decode(format!("task state {text}").into()))
}

impl Tasks {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self {
            db,
            address: String::new(),
        }
    }

    /// Tells the other servers where this one is.
    #[must_use]
    pub fn at(mut self, address: String) -> Self {
        self.address = address;
        self
    }

    pub async fn queue(&self, new: &NewTask<'_>) -> Result<String, DbError> {
        let mut tx = self.db.pool().begin().await?;
        let id = queue(&self.db, &mut tx, new).await?;
        tx.commit().await?;
        Ok(id)
    }

    /// How a task stands, and why it failed if it did.
    pub async fn state(&self, id: &str) -> Result<Option<(State, String)>, DbError> {
        let row = sqlx::query("SELECT state, reason FROM tasks WHERE id = $1")
            .bind(id)
            .fetch_optional(self.db.pool())
            .await?;
        row.map(|row| Ok((state(&row)?, row.try_get("reason")?)))
            .transpose()
    }

    /// The task of a line that runs now, or else the one that waits for a place.
    pub async fn current(&self, line: &str) -> Result<Option<String>, DbError> {
        let now = self.db.engine.now();
        sqlx::query(AssertSqlSafe(format!(
            "SELECT id FROM tasks WHERE line = $1 AND (state = 'running' OR (state = 'queued' AND due_ms <= {now})) ORDER BY state DESC LIMIT 1"
        )))
        .bind(line)
        .fetch_optional(self.db.pool())
        .await?
        .map(|row| Ok(row.try_get("id")?))
        .transpose()
    }

    /// A person is back, at `server`: what waits for their sign-in in this line can go on there. A server that still runs it keeps it.
    pub async fn come_back(&self, line: &str, person: &str, server: &str) -> Result<(), DbError> {
        let mut tx = self.db.pool().begin().await?;
        // In the order in which every change takes the two tasks of a line, so that none waits for the other.
        for state in [State::Running, State::Queued] {
            let row = sqlx::query("UPDATE tasks SET bound = $1 WHERE line = $2 AND person = $3 AND state = $4 RETURNING lane")
                .bind(server)
                .bind(line)
                .bind(person)
                .bind(state.as_str())
                .fetch_optional(&mut *tx)
                .await?;
            if let Some(row) = row
                && let Some(lane) = Lane::parse(&row.try_get::<String, _>("lane")?)
            {
                self.db.ring(&mut tx, lane).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    async fn beats(&self, server: &str) -> Result<Vec<Beat>, sqlx::Error> {
        let now = self.db.engine.now();
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO servers (id, seen_ms, address) VALUES ($1, {now}, $2) ON CONFLICT (id) DO UPDATE SET seen_ms = excluded.seen_ms"
        )))
        .bind(server)
        .bind(&self.address)
        .execute(self.db.pool())
        .await?;
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE tasks SET lease_ms = {now} + {LEASE_MS} WHERE server = $1 AND state = 'running' AND lease_ms > {now} RETURNING id, generation, stop"
        )))
        .bind(server)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(|row| {
            Ok(Beat {
                owned: Owned {
                    id: row.try_get("id")?,
                    generation: row.try_get("generation")?,
                },
                stop: row.try_get::<i64, _>("stop")? != 0,
            })
        })
        .collect()
    }

    pub(crate) async fn ask_to_stop(
        &self,
        workspace: &str,
        id: &str,
    ) -> Result<Stopping, sqlx::Error> {
        let now = self.db.engine.now();
        let mut tx = self.db.pool().begin().await?;
        let queued = sqlx::query(AssertSqlSafe(format!(
            "UPDATE tasks SET state = 'stopped', stop = 1, finished_ms = {now} WHERE id = $1 AND workspace = $2 AND state = 'queued'"
        )))
        .bind(id)
        .bind(workspace)
        .execute(&mut *tx)
        .await?;
        if queued.rows_affected() > 0 {
            tx.commit().await?;
            return Ok(Stopping::Stopped);
        }
        let running = sqlx::query(
            "UPDATE tasks SET stop = 1 WHERE id = $1 AND workspace = $2 AND state = 'running'",
        )
        .bind(id)
        .bind(workspace)
        .execute(&mut *tx)
        .await?;
        if running.rows_affected() > 0 {
            self.db.ring_stop(&mut tx).await?;
            tx.commit().await?;
            return Ok(Stopping::Asked);
        }
        let known = sqlx::query("SELECT 1 FROM tasks WHERE id = $1 AND workspace = $2")
            .bind(id)
            .bind(workspace)
            .fetch_optional(&mut *tx)
            .await?;
        Ok(if known.is_some() {
            Stopping::Over
        } else {
            Stopping::Unknown
        })
    }

    #[cfg(feature = "postgres")]
    async fn hear(&self) -> Result<(), sqlx::Error> {
        let mut listener = sqlx::postgres::PgListener::connect(&self.db.url).await?;
        listener.listen(CHANNEL).await?;
        loop {
            let heard = listener.recv().await?;
            match heard.payload() {
                STOP => self.db.bell.ring_stop(),
                lane => {
                    if let Some(lane) = Lane::parse(lane) {
                        self.db.bell.ring(lane);
                    }
                }
            }
        }
    }
}

#[async_trait]
impl TaskStore for Tasks {
    fn bell(&self) -> &Bell {
        &self.db.bell
    }

    async fn listen(&self) -> Result<(), TaskError> {
        #[cfg(feature = "postgres")]
        if self.db.engine == Engine::Postgres {
            return self.hear().await.map_err(failed);
        }
        std::future::pending().await
    }

    async fn due(&self, lane: Lane) -> Result<Due, TaskError> {
        take::due(&self.db, lane).await.map_err(failed)
    }

    async fn take(
        &self,
        server: &str,
        lane: Lane,
        workspace: &str,
        limit: usize,
    ) -> Result<Vec<Task>, TaskError> {
        take::queued(&self.db, server, lane, workspace, limit)
            .await
            .map_err(failed)
    }

    async fn take_over(
        &self,
        server: &str,
        lane: Lane,
        limit: usize,
    ) -> Result<Vec<Task>, TaskError> {
        take::lost(&self.db, server, lane, limit)
            .await
            .map_err(failed)
    }

    async fn take_abandoned(&self, server: &str) -> Result<Vec<(Task, Abandoned)>, TaskError> {
        take::abandoned(&self.db, server).await.map_err(failed)
    }

    async fn beat(&self, server: &str) -> Result<Vec<Beat>, TaskError> {
        self.beats(server).await.map_err(failed)
    }

    async fn leave(&self, server: &str) -> Result<(), TaskError> {
        // As one that was lost: its row still says for how long the people who were there have been away.
        let now = self.db.engine.now();
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE servers SET seen_ms = {now} - {LEASE_MS} WHERE id = $1"
        )))
        .bind(server)
        .execute(self.db.pool())
        .await
        .map(drop)
        .map_err(failed)
    }

    async fn finish(&self, owned: &Owned, ended: &End) -> Result<State, TaskError> {
        let mut tx = self.db.pool().begin().await.map_err(failed)?;
        let state = end(&self.db, &mut tx, owned, ended).await?;
        tx.commit().await.map_err(failed)?;
        Ok(state)
    }

    async fn stop(&self, workspace: &str, id: &str) -> Result<Stopping, TaskError> {
        self.ask_to_stop(workspace, id).await.map_err(failed)
    }

    async fn let_go(&self, owned: &Owned, broke: bool) -> Result<(), TaskError> {
        // A lease that is over counts as a lost server; none at all does not.
        sqlx::query("UPDATE tasks SET lease_ms = $1 WHERE id = $2 AND generation = $3 AND state = 'running'")
            .bind(i64::from(broke))
            .bind(&owned.id)
            .bind(owned.generation)
            .execute(self.db.pool())
            .await
            .map(drop)
            .map_err(failed)
    }
}
