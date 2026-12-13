//! Database side of the runtime protocol. Renewals only extend leases that
//! are still valid. A server that missed its deadline cannot reclaim a task here.

use super::{LEASE_MS, Tasks, end, failed, take};
#[cfg(feature = "postgres")]
use crate::db::{CHANNEL, Engine, STOP};
use async_trait::async_trait;
use loamz_agents_runtime::{
    Abandoned, Beat, Bell, Due, End, Lane, Owned, State, Stopping, Task, TaskError, TaskStore,
};
use sqlx::{AssertSqlSafe, Row};

impl Tasks {
    async fn renew_leases(&self, server: &str) -> Result<Vec<Beat>, sqlx::Error> {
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

    #[cfg(feature = "postgres")]
    async fn listen_for_notifications(&self) -> Result<(), sqlx::Error> {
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
            return self.listen_for_notifications().await.map_err(failed);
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
        self.renew_leases(server).await.map_err(failed)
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
