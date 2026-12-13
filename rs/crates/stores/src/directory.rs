//! The server's own workspaces and their members, for a server that runs without Loamz Data. A workspace keeps at least one admin.

use sqlx::Row;

use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
    db::Change,
    people::FORGET,
};

pub const ADMIN: &str = "admin";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Space {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceMember {
    pub subject: String,
    /// What their sign-in last said; both empty until they have signed in.
    pub name: String,
    pub email: String,
    pub role: String,
    pub added_ms: i64,
}

/// What came of changing who is in a workspace.
#[derive(Debug, PartialEq, Eq)]
pub enum Membered {
    Done,
    /// There is no such workspace, or no such member to take out.
    Missing,
    /// It would leave the workspace without an admin.
    LastAdmin,
}

#[derive(Clone)]
pub struct Directory {
    db: Db,
}

fn space(r: &sqlx::any::AnyRow) -> Result<Space, DbError> {
    Ok(Space {
        id: r.try_get("id")?,
        name: r.try_get("name")?,
        created_ms: r.try_get("created_ms")?,
    })
}

/// Whether taking `subject` out of the admins would leave none.
async fn only_admin(change: &mut Change, subject: &str) -> Result<bool, DbError> {
    let workspace = change.workspace().to_owned();
    let r = sqlx::query("SELECT CAST(COUNT(*) AS BIGINT) AS others, CAST(COALESCE(SUM(CASE WHEN subject = $2 THEN 1 ELSE 0 END), 0) AS BIGINT) AS mine FROM members WHERE workspace = $1 AND role = 'admin'")
        .bind(workspace)
        .bind(subject)
        .fetch_one(&mut **change)
        .await?;
    Ok(r.try_get::<i64, _>("mine")? == 1 && r.try_get::<i64, _>("others")? == 1)
}

impl Directory {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// A new workspace with `by` as its admin; `None` when the name is taken.
    pub async fn create(&self, name: &str, by: &str) -> Result<Option<Space>, DbError> {
        let (id, now) = (new_id(), now_ms());
        let mut tx = self.db.change(&id).await?;
        let made = sqlx::query("INSERT INTO workspaces (id, name, created_by, created_ms) VALUES ($1, $2, $3, $4) ON CONFLICT (name) DO NOTHING")
            .bind(&id)
            .bind(name)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if made == 0 {
            return Ok(None);
        }
        sqlx::query("INSERT INTO members (workspace, subject, role, added_by, added_ms) VALUES ($1, $2, 'admin', $2, $3)")
            .bind(&id)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now, by, "workspace.create", &id, name).await?;
        tx.commit().await?;
        Ok(Some(Space {
            id,
            name: name.to_owned(),
            created_ms: now,
        }))
    }

    pub async fn get(&self, id: &str) -> Result<Option<Space>, DbError> {
        sqlx::query("SELECT id, name, created_ms FROM workspaces WHERE id = $1")
            .bind(id)
            .fetch_optional(self.db.pool())
            .await?
            .as_ref()
            .map(space)
            .transpose()
    }

    /// The workspaces `subject` is in, with their role, by name.
    pub async fn of(&self, subject: &str) -> Result<Vec<(Space, String)>, DbError> {
        sqlx::query("SELECT w.id, w.name, w.created_ms, m.role FROM workspaces w JOIN members m ON m.workspace = w.id WHERE m.subject = $1 ORDER BY w.name")
            .bind(subject)
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(|r| Ok((space(r)?, r.try_get("role")?)))
            .collect()
    }

    pub async fn role(&self, workspace: &str, subject: &str) -> Result<Option<String>, DbError> {
        sqlx::query("SELECT role FROM members WHERE workspace = $1 AND subject = $2")
            .bind(workspace)
            .bind(subject)
            .fetch_optional(self.db.pool())
            .await?
            .map(|r| r.try_get("role").map_err(DbError::from))
            .transpose()
    }

    pub async fn members(&self, workspace: &str) -> Result<Vec<SpaceMember>, DbError> {
        sqlx::query(
            "SELECT m.subject, COALESCE(p.name, '') AS name, COALESCE(p.email, '') AS email, m.role, m.added_ms FROM members m LEFT JOIN people p ON p.subject = m.subject WHERE m.workspace = $1 ORDER BY m.added_ms, m.subject",
        )
        .bind(workspace)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(|r| {
            Ok(SpaceMember {
                subject: r.try_get("subject")?,
                name: r.try_get("name")?,
                email: r.try_get("email")?,
                role: r.try_get("role")?,
                added_ms: r.try_get("added_ms")?,
            })
        })
        .collect()
    }

    /// Adds a member or changes their role.
    pub async fn set(
        &self,
        workspace: &str,
        subject: &str,
        role: &str,
        by: &str,
    ) -> Result<Membered, DbError> {
        if self.get(workspace).await?.is_none() {
            return Ok(Membered::Missing);
        }
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        if role != ADMIN && only_admin(&mut tx, subject).await? {
            return Ok(Membered::LastAdmin);
        }
        sqlx::query("INSERT INTO members (workspace, subject, role, added_by, added_ms) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (workspace, subject) DO UPDATE SET role = $3")
            .bind(workspace)
            .bind(subject)
            .bind(role)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now, by, "member.set", subject, role).await?;
        tx.commit().await?;
        Ok(Membered::Done)
    }

    pub async fn remove(
        &self,
        workspace: &str,
        subject: &str,
        by: &str,
    ) -> Result<Membered, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        if only_admin(&mut tx, subject).await? {
            return Ok(Membered::LastAdmin);
        }
        let gone = sqlx::query("DELETE FROM members WHERE workspace = $1 AND subject = $2")
            .bind(workspace)
            .bind(subject)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if gone == 0 {
            return Ok(Membered::Missing);
        }
        sqlx::query(FORGET)
            .bind(workspace)
            .bind(subject)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now, by, "member.remove", subject, "").await?;
        tx.commit().await?;
        Ok(Membered::Done)
    }
}
