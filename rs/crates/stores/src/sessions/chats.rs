//! A person's conversations: what they see of one, and what they do with it. Everything here names the workspace and the person;
//! somebody else's conversation is as good as none.

use loamz_agents_kernel::{Cause, Entry, Message, Role};
use loamz_agents_runtime::State;
use sqlx::{AssertSqlSafe, Row};

use super::{ROW, SessionKind, SessionRow, Sessions, files, session_row};
use crate::{Approvals, DbError, PendingApproval, audit, clock::now_ms, tasks::LEASE_MS};

/// How a conversation stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doing {
    Nothing,
    /// Something was said and waits for a place.
    InLine,
    Working,
    /// The person has to decide something.
    Waiting,
    /// The last turn did not come to its end, and why.
    Failed(String),
}

/// What a person sees when they open a conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    pub said: Vec<Entry>,
    /// Sent, and not taken in by the agent yet.
    pub unread: Vec<Entry>,
    pub doing: Doing,
    pub asks: Vec<PendingApproval>,
}

/// How deleting a conversation went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deletion {
    Done,
    /// It is not the person's, or does not exist: the same answer.
    NotFound,
    /// It is being answered; it was told to stop.
    Busy,
}

impl Sessions {
    /// One conversation, if it is the person's and in the workspace.
    pub async fn chat(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
    ) -> Result<Option<SessionRow>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {ROW} FROM sessions WHERE id = $1 AND workspace = $2 AND owner = $3 AND kind = $4"
        )))
        .bind(id)
        .bind(workspace)
        .bind(owner)
        .bind(SessionKind::Chat.as_str())
        .fetch_optional(self.db.pool())
        .await?
        .as_ref()
        .map(session_row)
        .transpose()
    }

    pub async fn talk(&self, workspace: &str, session: &str) -> Result<Talk, DbError> {
        // Before what was said: a message that is taken in meanwhile is then seen twice rather than not at all.
        let mut unread = self.unread(session).await?;
        let doing = self.doing(session).await?;
        let said = self.said_after(session, 0).await?;
        unread.retain(|waits| said.iter().all(|entry| entry.id != waits.id));
        Ok(Talk {
            said,
            unread,
            doing,
            asks: Approvals::new(self.db.clone())
                .waiting_in(workspace, session)
                .await?,
        })
    }

    async fn unread(&self, session: &str) -> Result<Vec<Entry>, DbError> {
        sqlx::query("SELECT id, body, files, due_ms FROM wakes WHERE session_id = $1 AND taken_ms = 0 AND cause = $2 ORDER BY due_ms, id")
            .bind(session)
            .bind(Cause::Message.as_str())
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|row| {
                Ok(Entry {
                    id: row.try_get("id")?,
                    seq: 0,
                    cause: Cause::Message,
                    at_ms: row.try_get("due_ms")?,
                    message: Message::new(Role::User, row.try_get::<String, _>("body")?),
                    files: files(row)?,
                })
            })
            .collect()
    }

    async fn doing(&self, session: &str) -> Result<Doing, DbError> {
        // The newest two are the turn that is due, or under way with one behind it, or else the last one that ended.
        let rows = sqlx::query(
            "SELECT state, reason FROM tasks WHERE line = $1 ORDER BY created_ms DESC, id LIMIT 2",
        )
        .bind(session)
        .fetch_all(self.db.pool())
        .await?;
        let states = rows
            .iter()
            .map(|row| {
                Ok((
                    State::parse(&row.try_get::<String, _>("state")?),
                    row.try_get("reason")?,
                ))
            })
            .collect::<Result<Vec<(Option<State>, String)>, DbError>>()?;
        let any = |wanted| states.iter().any(|(state, _)| *state == Some(wanted));
        Ok(if any(State::Running) {
            Doing::Working
        } else if any(State::Queued) {
            Doing::InLine
        } else {
            match states.into_iter().next() {
                Some((Some(State::Waiting), _)) => Doing::Waiting,
                Some((Some(State::Failed), reason)) => Doing::Failed(reason),
                _ => Doing::Nothing,
            }
        })
    }

    /// The place of the newest thing in the conversation.
    pub async fn position(&self, session: &str) -> Result<i64, DbError> {
        Ok(
            sqlx::query("SELECT COALESCE(MAX(seq), 0) AS n FROM messages WHERE session_id = $1")
                .bind(session)
                .fetch_one(self.db.pool())
                .await?
                .try_get("n")?,
        )
    }

    /// Whether files ever came with a message.
    pub async fn has_files(&self, session: &str) -> Result<bool, DbError> {
        let found =
            sqlx::query("SELECT 1 FROM messages WHERE session_id = $1 AND files <> '[]' LIMIT 1")
                .bind(session)
                .fetch_optional(self.db.pool())
                .await?;
        Ok(found.is_some())
    }

    /// Renames a conversation; `false` when it is not the person's. The order of the list does not change.
    pub async fn rename(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
        title: &str,
    ) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let changed = sqlx::query("UPDATE sessions SET title = $1 WHERE id = $2 AND workspace = $3 AND owner = $4 AND kind = $5")
            .bind(title)
            .bind(id)
            .bind(workspace)
            .bind(owner)
            .bind(SessionKind::Chat.as_str())
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() == 0 {
            return Ok(false);
        }
        audit::record(&mut tx, now_ms(), owner, "session.rename", id, "").await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Changes the version a conversation tries out; `false` when it is not the person's or tries out none. Whether the person may use
    /// that version is the caller's to check. A call that is under way finishes on the version it started with.
    pub async fn try_version(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
        version: i64,
    ) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let changed = sqlx::query("UPDATE sessions SET version = $1 WHERE id = $2 AND workspace = $3 AND owner = $4 AND kind = $5 AND version > 0")
            .bind(version)
            .bind(id)
            .bind(workspace)
            .bind(owner)
            .bind(SessionKind::Chat.as_str())
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() == 0 {
            return Ok(false);
        }
        let detail = version.to_string();
        audit::record(&mut tx, now_ms(), owner, "session.version", id, &detail).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Deletes a conversation with everything in it. Its tasks stay as the history of what ran, and the tokens they used stay counted.
    /// One that is being answered is told to stop, and the answer is `Busy`: ask again.
    pub async fn delete(
        &self,
        workspace: &str,
        owner: &str,
        id: &str,
    ) -> Result<Deletion, DbError> {
        if self.chat(workspace, owner, id).await?.is_none() {
            return Ok(Deletion::NotFound);
        }
        self.remove(workspace, id, owner).await
    }

    /// Deletes an always-on agent, as `delete` does a conversation. Whether `by` may is the caller's to check.
    pub async fn delete_always_on(
        &self,
        workspace: &str,
        id: &str,
        by: &str,
    ) -> Result<Deletion, DbError> {
        if self.always_on_agent(workspace, id).await?.is_none() {
            return Ok(Deletion::NotFound);
        }
        self.remove(workspace, id, by).await
    }

    async fn remove(&self, workspace: &str, id: &str, by: &str) -> Result<Deletion, DbError> {
        let mut tx = self.db.pool().begin().await?;
        let running =
            sqlx::query("UPDATE tasks SET stop = 1 WHERE line = $1 AND state = 'running'")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        if running.rows_affected() > 0 {
            self.db.ring_stop(&mut tx).await?;
            tx.commit().await?;
            return Ok(Deletion::Busy);
        }
        let now = self.db.engine.now();
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE tasks SET state = 'stopped', stop = 1, finished_ms = {now} WHERE line = $1 AND state = 'queued'"
        )))
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM sessions WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let mut tx = crate::Db::lock(tx, workspace).await?;
        audit::record(&mut tx, now_ms(), by, "session.delete", id, "").await?;
        tx.commit().await?;
        Ok(Deletion::Done)
    }

    /// Where a conversation is worked on: here (nothing), or at the address of another server that is up. Where nobody is, it becomes
    /// `here`; and so it does when `take` says that the other one cannot be reached.
    pub async fn home(
        &self,
        session: &str,
        person: &str,
        here: &str,
        take: bool,
    ) -> Result<Option<String>, DbError> {
        let now = self.db.engine.now();
        let Some(row) = sqlx::query(AssertSqlSafe(format!(
            "SELECT s.home, CASE WHEN v.seen_ms > {now} - {LEASE_MS} THEN v.address ELSE '' END AS address \
             FROM sessions s LEFT JOIN servers v ON v.id = s.home WHERE s.id = $1"
        )))
        .bind(session)
        .fetch_optional(self.db.pool())
        .await?
        else {
            return Ok(None);
        };
        let home: String = row.try_get("home")?;
        let address: String = row.try_get("address")?;
        if home == here {
            return Ok(None);
        }
        if !take && !address.is_empty() {
            return Ok(Some(address));
        }
        let moved = sqlx::query("UPDATE sessions SET home = $1 WHERE id = $2 AND home = $3")
            .bind(here)
            .bind(session)
            .bind(&home)
            .execute(self.db.pool())
            .await?;
        if moved.rows_affected() > 0 {
            self.tasks().come_back(session, person, here).await?;
        }
        // When two servers wanted it at once, the other one has it; it is found at the next look.
        Ok(None)
    }
}
