//! Messages between things in a workspace, and who listens to which topic. Sending is part of the transaction that causes it; handling
//! is by claim with a lease, so a message is handled by one server at a time and one that was lost with its server comes back.

use loamz_agents_kernel::{Actor, Topic};
use sqlx::Row;

use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
};

/// A message is given up on after this many tries.
pub const MAX_TRIES: i64 = 3;
/// What one message may carry.
pub const MAX_BODY: usize = 64 * 1024;

/// A message handed to whoever claimed it.
#[derive(Clone, Debug)]
pub struct Delivery {
    pub id: String,
    pub workspace: String,
    pub to: Actor,
    pub from: String,
    /// The topic it came through, empty when it was sent to the actor directly.
    pub topic: String,
    pub kind: String,
    pub body: String,
    pub attempt: i64,
}

#[derive(Clone)]
pub struct Bus {
    db: Db,
}

impl Bus {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Who hears a topic, and nothing else: a replacement of the whole list for one actor, in one transaction.
    pub async fn set_subscriptions(
        &self,
        workspace: &str,
        actor: &Actor,
        topics: &[Topic],
        by: &str,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        sqlx::query(
            "DELETE FROM subscriptions WHERE workspace = $1 AND actor_kind = $2 AND actor_key = $3",
        )
        .bind(workspace)
        .bind(actor.kind())
        .bind(actor.key())
        .execute(&mut *tx)
        .await?;
        for topic in topics {
            sqlx::query("INSERT INTO subscriptions (workspace, topic, actor_kind, actor_key, created_by, created_ms) VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING")
                .bind(workspace)
                .bind(topic.name())
                .bind(actor.kind())
                .bind(actor.key())
                .bind(by)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        let detail = topics.iter().map(Topic::name).collect::<Vec<_>>().join(",");
        audit::record(
            &mut tx,
            now,
            by,
            "subscriptions.set",
            &actor.to_string(),
            &detail,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn subscriptions(
        &self,
        workspace: &str,
        actor: &Actor,
    ) -> Result<Vec<String>, DbError> {
        sqlx::query("SELECT topic FROM subscriptions WHERE workspace = $1 AND actor_kind = $2 AND actor_key = $3 ORDER BY topic")
            .bind(workspace)
            .bind(actor.kind())
            .bind(actor.key())
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|r| r.try_get("topic").map_err(DbError::from))
            .collect()
    }

    /// Drops every subscription of an actor that is going away.
    pub async fn forget(&self, workspace: &str, actor: &Actor) -> Result<(), DbError> {
        sqlx::query(
            "DELETE FROM subscriptions WHERE workspace = $1 AND actor_kind = $2 AND actor_key = $3",
        )
        .bind(workspace)
        .bind(actor.kind())
        .bind(actor.key())
        .execute(self.db.pool())
        .await?;
        Ok(())
    }

    /// Writes a message for every actor that listens to `topic`, in one transaction with its audit entry. How many it reached.
    pub async fn publish(
        &self,
        workspace: &str,
        topic: &Topic,
        from: &str,
        kind: &str,
        body: &str,
    ) -> Result<usize, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let listeners = fan_out(&mut tx, workspace, topic, from, kind, body, now).await?;
        audit::record(
            &mut tx,
            now,
            from,
            "topic.publish",
            topic.name(),
            &format!("{listeners} listeners"),
        )
        .await?;
        tx.commit().await?;
        Ok(listeners)
    }

    /// Writes one message for one actor.
    pub async fn send(
        &self,
        workspace: &str,
        to: &Actor,
        from: &str,
        kind: &str,
        body: &str,
    ) -> Result<String, DbError> {
        let now = now_ms();
        let mut tx = self.db.pool().begin().await?;
        let id = insert(
            &mut tx,
            workspace,
            (to.kind(), to.key()),
            from,
            "",
            kind,
            body,
            now,
        )
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    /// The oldest message for any actor of `kind` that is waiting (or whose handler was lost), claimed for `lease_ms`. `None` when there
    /// is none, or another server got it first.
    pub async fn claim(&self, kind: &str, lease_ms: i64) -> Result<Option<Delivery>, DbError> {
        let now = now_ms();
        // Messages lost with their server too many times are given up on, and the loss is on record.
        sqlx::query("UPDATE mailbox SET state = 'dead', error = 'handled too many times without finishing', updated_ms = $1 WHERE to_kind = $2 AND state = 'claimed' AND lease_until < $1 AND attempt >= $3")
            .bind(now)
            .bind(kind)
            .bind(MAX_TRIES)
            .execute(self.db.pool())
            .await?;
        let Some(next) = sqlx::query("SELECT id FROM mailbox WHERE to_kind = $1 AND (state = 'pending' OR (state = 'claimed' AND lease_until < $2)) ORDER BY created_ms, id LIMIT 1")
            .bind(kind)
            .bind(now)
            .fetch_optional(self.db.pool())
            .await?
        else {
            return Ok(None);
        };
        let id: String = next.try_get("id")?;
        let taken = sqlx::query("UPDATE mailbox SET state = 'claimed', lease_until = $1, attempt = attempt + 1, updated_ms = $2 WHERE id = $3 AND (state = 'pending' OR (state = 'claimed' AND lease_until < $2))")
            .bind(now + lease_ms)
            .bind(now)
            .bind(&id)
            .execute(self.db.pool())
            .await?
            .rows_affected();
        if taken == 0 {
            return Ok(None);
        }
        let r = sqlx::query("SELECT id, workspace, to_kind, to_key, from_actor, topic, kind, body, attempt FROM mailbox WHERE id = $1")
            .bind(&id)
            .fetch_one(self.db.pool())
            .await?;
        let to = Actor::new(
            &r.try_get::<String, _>("to_kind")?,
            &r.try_get::<String, _>("to_key")?,
        )
        .map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
        Ok(Some(Delivery {
            id,
            workspace: r.try_get("workspace")?,
            to,
            from: r.try_get("from_actor")?,
            topic: r.try_get("topic")?,
            kind: r.try_get("kind")?,
            body: r.try_get("body")?,
            attempt: r.try_get("attempt")?,
        }))
    }

    /// The message was handled. `Err(reason)` records why it was not (it is tried again until `MAX_TRIES`).
    pub async fn finish(&self, id: &str, result: Result<(), &str>) -> Result<(), DbError> {
        let now = now_ms();
        match result {
            Ok(()) => sqlx::query("UPDATE mailbox SET state = 'done', lease_until = 0, updated_ms = $1 WHERE id = $2 AND state = 'claimed'")
                .bind(now)
                .bind(id)
                .execute(self.db.pool())
                .await?,
            Err(reason) => sqlx::query("UPDATE mailbox SET state = CASE WHEN attempt >= $1 THEN 'dead' ELSE 'pending' END, lease_until = 0, error = $2, updated_ms = $3 WHERE id = $4 AND state = 'claimed'")
                .bind(MAX_TRIES)
                .bind(reason)
                .bind(now)
                .bind(id)
                .execute(self.db.pool())
                .await?,
        };
        Ok(())
    }

    /// How many messages are in each state, for one actor kind (what a person looking at a stuck system asks first).
    pub async fn counts(&self, kind: &str) -> Result<Vec<(String, i64)>, DbError> {
        sqlx::query("SELECT state, CAST(COUNT(*) AS BIGINT) AS n FROM mailbox WHERE to_kind = $1 GROUP BY state ORDER BY state")
            .bind(kind)
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|r| Ok((r.try_get("state")?, r.try_get("n")?)))
            .collect()
    }
}

/// Writes one message for every actor of the workspace that listens to `topic`, inside the caller's transaction. How many.
pub(crate) async fn fan_out(
    tx: &mut sqlx::AnyConnection,
    workspace: &str,
    topic: &Topic,
    from: &str,
    kind: &str,
    body: &str,
    now: i64,
) -> Result<usize, DbError> {
    let listeners = sqlx::query("SELECT actor_kind, actor_key FROM subscriptions WHERE workspace = $1 AND topic = $2 ORDER BY actor_kind, actor_key")
        .bind(workspace)
        .bind(topic.name())
        .fetch_all(&mut *tx)
        .await?;
    for l in &listeners {
        insert(
            tx,
            workspace,
            (
                &l.try_get::<String, _>("actor_kind")?,
                &l.try_get::<String, _>("actor_key")?,
            ),
            from,
            topic.name(),
            kind,
            body,
            now,
        )
        .await?;
    }
    Ok(listeners.len())
}

#[allow(clippy::too_many_arguments)]
async fn insert(
    tx: &mut sqlx::AnyConnection,
    workspace: &str,
    to: (&str, &str),
    from: &str,
    topic: &str,
    kind: &str,
    body: &str,
    now: i64,
) -> Result<String, DbError> {
    // Time-ordered ids: messages sent within one millisecond are still claimed in the order they were sent.
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO mailbox (id, workspace, to_kind, to_key, from_actor, topic, kind, body, state, attempt, lease_until, error, created_ms, updated_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'pending', 0, 0, '', $9, $9)")
        .bind(&id)
        .bind(workspace)
        .bind(to.0)
        .bind(to.1)
        .bind(from)
        .bind(topic)
        .bind(kind)
        .bind(body)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    Ok(id)
}
