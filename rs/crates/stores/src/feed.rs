//! Reading a feed from elsewhere, each item exactly once: the cursor moves in the same transaction that publishes the events, and only
//! from where the reader started, so of two servers that read the same page one publishes it.

use loamz_agents_kernel::Topic;
use sqlx::{AssertSqlSafe, Row};

use crate::{
    Db, DbError, audit,
    clock::now_ms,
    events::{NewEvent, PublishResult, publish},
};

/// One item of a feed, to be published on a topic.
#[derive(Clone, Debug)]
pub struct Item {
    pub topic: Topic,
    /// Its id where it comes from.
    pub id: String,
    pub body: String,
}

#[derive(Clone)]
pub struct Feed {
    db: Db,
}

impl Feed {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// The workspaces worth reading for: they have a workflow identity and something listens to one of `topics`. The cursors of all
    /// others are forgotten.
    pub async fn listening(&self, topics: &[&str]) -> Result<Vec<String>, DbError> {
        let marks = (1..=topics.len())
            .map(|i| format!("${i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let wanted = format!(
            "SELECT DISTINCT s.workspace FROM triggers s JOIN workflow_identities i ON i.workspace = s.workspace WHERE s.topic IN ({marks})"
        );
        let mut forget = sqlx::query(AssertSqlSafe(format!(
            "DELETE FROM event_cursors WHERE workspace NOT IN ({wanted})"
        )));
        let sql = AssertSqlSafe(wanted.clone());
        let mut found = sqlx::query(sql);
        for t in topics {
            forget = forget.bind((*t).to_owned());
            found = found.bind((*t).to_owned());
        }
        forget.execute(self.db.pool()).await?;
        found
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|r| r.try_get("workspace").map_err(DbError::from))
            .collect()
    }

    pub async fn cursor(&self, workspace: &str) -> Result<Option<String>, DbError> {
        sqlx::query("SELECT cursor FROM event_cursors WHERE workspace = $1")
            .bind(workspace)
            .fetch_optional(self.db.pool())
            .await?
            .map(|r| r.try_get("cursor").map_err(DbError::from))
            .transpose()
    }

    /// Where reading starts, when it has not before.
    pub async fn begin(&self, workspace: &str, cursor: &str) -> Result<(), DbError> {
        sqlx::query("INSERT INTO event_cursors (workspace, cursor, updated_ms) VALUES ($1, $2, $3) ON CONFLICT (workspace) DO NOTHING")
            .bind(workspace)
            .bind(cursor)
            .bind(now_ms())
            .execute(self.db.pool())
            .await?;
        Ok(())
    }

    /// Publishes `items` and moves the cursor from `from` to `to`, together. `false` (and nothing written) when the cursor is no longer
    /// at `from` because someone else has read this page, or when too much is waiting already: it is read again later.
    pub async fn take(
        &self,
        workspace: &str,
        from: &str,
        to: &str,
        source: &str,
        items: &[Item],
    ) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let moved = sqlx::query("UPDATE event_cursors SET cursor = $1, updated_ms = $2 WHERE workspace = $3 AND cursor = $4")
            .bind(to)
            .bind(now)
            .bind(workspace)
            .bind(from)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if moved == 0 {
            return Ok(false);
        }
        let mut heard = 0;
        for item in items {
            let event = NewEvent {
                topic: &item.topic,
                id: &item.id,
                body: &item.body,
                person: None,
            };
            match publish(&self.db, &mut tx, &event).await? {
                PublishResult::Delivered(_, listeners) => heard += listeners,
                PublishResult::Duplicate(_) => {}
                PublishResult::WorkspaceOverloaded => return Ok(false),
            }
        }
        if heard > 0 {
            let detail = format!("{} events, {heard} listeners", items.len());
            audit::record(&mut tx, now, source, "events.received", workspace, &detail).await?;
        }
        tx.commit().await?;
        Ok(true)
    }
}
