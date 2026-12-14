//! The people behind the members: what they are called, and the invitations that wait for someone to sign in. An address is in small
//! letters, and only ever one that the person's sign-in provider verified: whoever holds it is let into what it was invited to.
//!
//! The audit trail cannot be rewritten when a person is erased, so it never holds an address.

use sqlx::Row;

use crate::{Db, DbError, audit, clock::now_ms};

/// Forgets what a person is called once no other workspace has them. It takes the workspace they leave and the person.
pub(crate) const FORGET: &str = "DELETE FROM people WHERE subject = $2 AND NOT EXISTS (SELECT 1 FROM members WHERE subject = $2 AND workspace <> $1)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitation {
    pub email: String,
    pub role: String,
    pub invited_ms: i64,
}

/// What came of inviting an address.
#[derive(Debug, PartialEq, Eq)]
pub enum Invited {
    Done,
    /// A member signs in with that address already.
    MemberAlready,
    /// There is no such workspace.
    Missing,
}

#[derive(Clone)]
pub struct People {
    db: Db,
}

impl People {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// A person signed in: they join what their address was invited to, and members are remembered by the name they have now.
    pub async fn signed_in(&self, subject: &str, name: &str, email: &str) -> Result<(), DbError> {
        if !email.is_empty() {
            self.join(subject, email).await?;
        }
        sqlx::query("INSERT INTO people (subject, name, email) SELECT subject, CAST($2 AS TEXT), CAST($3 AS TEXT) FROM members WHERE subject = $1 LIMIT 1 ON CONFLICT (subject) DO UPDATE SET name = excluded.name, email = excluded.email WHERE people.name <> excluded.name OR people.email <> excluded.email")
            .bind(subject)
            .bind(name)
            .bind(email)
            .execute(self.db.pool())
            .await?;
        Ok(())
    }

    async fn join(&self, subject: &str, email: &str) -> Result<(), DbError> {
        let waiting = sqlx::query("SELECT workspace FROM invitations WHERE email = $1")
            .bind(email)
            .fetch_all(self.db.pool())
            .await?;
        for row in waiting {
            let workspace: String = row.try_get("workspace")?;
            let now = now_ms();
            let mut tx = self.db.change(&workspace).await?;
            // Taken by whoever deletes it: it may have been withdrawn, or used by another request of the same person.
            let taken = sqlx::query("DELETE FROM invitations WHERE workspace = $1 AND email = $2 RETURNING role, invited_by")
                .bind(&workspace)
                .bind(email)
                .fetch_optional(&mut *tx)
                .await?;
            let Some(taken) = taken else { continue };
            let role: String = taken.try_get("role")?;
            sqlx::query("INSERT INTO members (workspace, subject, role, added_by, added_ms) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (workspace, subject) DO NOTHING")
                .bind(&workspace)
                .bind(subject)
                .bind(&role)
                .bind(taken.try_get::<String, _>("invited_by")?)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            audit::record(&mut tx, now, subject, "member.join", subject, &role).await?;
            tx.commit().await?;
        }
        Ok(())
    }

    pub async fn invitations(&self, workspace: &str) -> Result<Vec<Invitation>, DbError> {
        sqlx::query(
            "SELECT email, role, invited_ms FROM invitations WHERE workspace = $1 ORDER BY email",
        )
        .bind(workspace)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(|r| {
            Ok(Invitation {
                email: r.try_get("email")?,
                role: r.try_get("role")?,
                invited_ms: r.try_get("invited_ms")?,
            })
        })
        .collect()
    }

    /// Invites an address, or changes the role it was invited with.
    pub async fn invite(
        &self,
        workspace: &str,
        email: &str,
        role: &str,
        by: &str,
    ) -> Result<Invited, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let found = sqlx::query("SELECT CAST(COUNT(m.subject) AS BIGINT) AS members FROM workspaces w LEFT JOIN people p ON p.email = $2 LEFT JOIN members m ON m.workspace = w.id AND m.subject = p.subject WHERE w.id = $1 GROUP BY w.id")
            .bind(workspace)
            .bind(email)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(found) = found else {
            return Ok(Invited::Missing);
        };
        if found.try_get::<i64, _>("members")? > 0 {
            return Ok(Invited::MemberAlready);
        }
        sqlx::query("INSERT INTO invitations (workspace, email, role, invited_by, invited_ms) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (workspace, email) DO UPDATE SET role = excluded.role")
            .bind(workspace)
            .bind(email)
            .bind(role)
            .bind(by)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now, by, "member.invite", "", role).await?;
        tx.commit().await?;
        Ok(Invited::Done)
    }

    /// Takes an invitation back. `false` when there is none.
    pub async fn withdraw(&self, workspace: &str, email: &str, by: &str) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let gone = sqlx::query("DELETE FROM invitations WHERE workspace = $1 AND email = $2")
            .bind(workspace)
            .bind(email)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if gone == 0 {
            return Ok(false);
        }
        audit::record(&mut tx, now_ms(), by, "member.uninvite", "", "").await?;
        tx.commit().await?;
        Ok(true)
    }
}
