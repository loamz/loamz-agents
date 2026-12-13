//! Reading another system's events, each exactly once: the cursor moves in the same transaction that publishes the events, and only from
//! where the reader started, so of two servers that read the same page one publishes it.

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
    pub id: String, // Its id where it comes from
    pub body: String,
}

/// A connection whose events somebody waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedConnection {
    pub workspace: String,
    pub connection: String,
}

/// One page, and where reading stood before and after it.
pub struct FeedPage<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub items: &'a [Item],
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

    /// The connections of a kind that are worth reading: they have a secret to read with, and something in the workspace listens to one
    /// of `topics`. Where reading the others had got to is forgotten.
    pub async fn listening(
        &self,
        kind: &str,
        topics: &[&str],
    ) -> Result<Vec<FeedConnection>, DbError> {
        let marks: Vec<String> = (2..topics.len() + 2).map(|n| format!("${n}")).collect();
        let wanted = format!(
            "SELECT c.workspace, c.id FROM connections c WHERE c.kind = $1 AND c.deleted = 0 AND c.secret_ref <> '' \
             AND EXISTS (SELECT 1 FROM triggers t WHERE t.workspace = c.workspace AND t.topic IN ({}))",
            marks.join(", ")
        );
        let mut query = sqlx::query(AssertSqlSafe(wanted)).bind(kind.to_owned());
        for topic in topics {
            query = query.bind((*topic).to_owned());
        }
        let found = query.fetch_all(self.db.pool()).await?;
        let found = found
            .iter()
            .map(|row| {
                Ok(FeedConnection {
                    workspace: row.try_get("workspace")?,
                    connection: row.try_get("id")?,
                })
            })
            .collect::<Result<Vec<_>, DbError>>()?;

        self.forget_others(kind, &found).await?;
        Ok(found)
    }

    async fn forget_others(&self, kind: &str, kept: &[FeedConnection]) -> Result<(), DbError> {
        let rows = sqlx::query("SELECT e.connection_id FROM event_cursors e JOIN connections c ON c.id = e.connection_id WHERE c.kind = $1")
            .bind(kind)
            .fetch_all(self.db.pool())
            .await?;
        for row in rows {
            let id: String = row.try_get("connection_id")?;
            if kept.iter().any(|connection| connection.connection == id) {
                continue;
            }
            sqlx::query("DELETE FROM event_cursors WHERE connection_id = $1")
                .bind(id)
                .execute(self.db.pool())
                .await?;
        }
        Ok(())
    }

    pub async fn cursor(&self, connection: &str) -> Result<Option<String>, DbError> {
        sqlx::query("SELECT cursor FROM event_cursors WHERE connection_id = $1")
            .bind(connection)
            .fetch_optional(self.db.pool())
            .await?
            .map(|row| row.try_get("cursor").map_err(DbError::from))
            .transpose()
    }

    /// Where reading starts, when it has not before.
    pub async fn begin(&self, connection: &str, cursor: &str) -> Result<(), DbError> {
        sqlx::query("INSERT INTO event_cursors (connection_id, cursor, updated_ms) VALUES ($1, $2, $3) ON CONFLICT (connection_id) DO NOTHING")
            .bind(connection)
            .bind(cursor)
            .bind(now_ms())
            .execute(self.db.pool())
            .await?;
        Ok(())
    }

    /// Publishes a page and moves the cursor over it, together. `false` (and nothing written) when somebody else has read this page, or
    /// when too much is waiting already: it is read again later.
    pub async fn take(
        &self,
        connection: &FeedConnection,
        page: &FeedPage<'_>,
    ) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(&connection.workspace).await?;
        let moved = sqlx::query("UPDATE event_cursors SET cursor = $1, updated_ms = $2 WHERE connection_id = $3 AND cursor = $4")
            .bind(page.to)
            .bind(now)
            .bind(&connection.connection)
            .bind(page.from)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if moved == 0 {
            return Ok(false);
        }

        let mut heard = 0;
        for item in page.items {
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
            let source = format!("connection/{}", connection.connection);
            let detail = format!("{} events, {heard} listeners", page.items.len());
            let workspace = &connection.workspace;
            audit::record(&mut tx, now, &source, "events.received", workspace, &detail).await?;
        }
        tx.commit().await?;
        Ok(true)
    }
}
