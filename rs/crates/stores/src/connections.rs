//! Workspace MCP connections. The database keeps only the vault reference.

use sqlx::{Row, any::AnyRow};

use crate::{Db, DbError, Saved, audit, clock::now_ms};

#[derive(Clone)]
pub struct Connection {
    pub id: String,
    pub owner: String,
    pub name: String,
    pub url: String,
    pub secret_ref: String,
    pub created_ms: i64,
}

pub struct NewConnection<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub url: &'a str,
    pub secret_ref: &'a str,
}

#[derive(Clone)]
pub struct Connections {
    db: Db,
}

fn connection(row: &AnyRow) -> Result<Connection, DbError> {
    Ok(Connection {
        id: row.try_get("id")?,
        owner: row.try_get("owner")?,
        name: row.try_get("name")?,
        url: row.try_get("url")?,
        secret_ref: row.try_get("secret_ref")?,
        created_ms: row.try_get("created_ms")?,
    })
}

impl Connections {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn list(&self, workspace: &str) -> Result<Vec<Connection>, DbError> {
        sqlx::query("SELECT id, owner, name, url, secret_ref, created_ms FROM connections WHERE workspace = $1 AND deleted = 0 ORDER BY name")
            .bind(workspace).fetch_all(self.db.pool()).await?.iter().map(connection).collect()
    }

    pub async fn get(&self, workspace: &str, id: &str) -> Result<Option<Connection>, DbError> {
        sqlx::query("SELECT id, owner, name, url, secret_ref, created_ms FROM connections WHERE workspace = $1 AND id = $2 AND deleted = 0")
            .bind(workspace).bind(id).fetch_optional(self.db.pool()).await?.as_ref().map(connection).transpose()
    }

    pub async fn named(&self, workspace: &str, name: &str) -> Result<Option<Connection>, DbError> {
        sqlx::query("SELECT id, owner, name, url, secret_ref, created_ms FROM connections WHERE workspace = $1 AND name = $2 AND deleted = 0")
            .bind(workspace).bind(name).fetch_optional(self.db.pool()).await?.as_ref().map(connection).transpose()
    }

    #[must_use]
    pub fn new_id() -> String {
        crate::clock::new_id()
    }

    pub async fn create(
        &self,
        workspace: &str,
        owner: &str,
        c: &NewConnection<'_>,
    ) -> Result<Saved<Connection>, DbError> {
        let created_ms = now_ms();
        let mut tx = self.db.pool().begin().await?;
        let inserted = sqlx::query("INSERT INTO connections (id, workspace, owner, name, url, secret_ref, created_ms) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (workspace, name) DO NOTHING")
            .bind(c.id).bind(workspace).bind(owner).bind(c.name).bind(c.url).bind(c.secret_ref).bind(created_ms)
            .execute(&mut *tx).await?;
        if inserted.rows_affected() == 0 {
            return Ok(Saved::NameTaken);
        }
        audit::record(
            &mut tx,
            workspace,
            created_ms,
            owner,
            "connection.create",
            c.id,
            "",
        )
        .await?;
        tx.commit().await?;
        Ok(Saved::Done(Connection {
            id: c.id.into(),
            owner: owner.into(),
            name: c.name.into(),
            url: c.url.into(),
            secret_ref: c.secret_ref.into(),
            created_ms,
        }))
    }

    /// Hide and audit the connection before deleting its secret. A tombstone retains the name
    /// so that an older agent version cannot be redirected to a newly registered server.
    pub async fn delete(
        &self,
        workspace: &str,
        actor: &str,
        admin: bool,
        id: &str,
    ) -> Result<Option<String>, DbError> {
        let mut tx = self.db.pool().begin().await?;
        let deleted = sqlx::query("UPDATE connections SET deleted = 1, url = '' WHERE workspace = $1 AND id = $2 AND (owner = $3 OR $4 = 1) AND deleted = 0 RETURNING secret_ref")
            .bind(workspace).bind(id).bind(actor).bind(i64::from(admin)).fetch_optional(&mut *tx).await?;
        let secret_ref = if let Some(row) = deleted {
            audit::record(
                &mut tx,
                workspace,
                now_ms(),
                actor,
                "connection.delete",
                id,
                "",
            )
            .await?;
            Some(row.try_get("secret_ref")?)
        } else {
            let row = sqlx::query("SELECT secret_ref FROM connections WHERE workspace = $1 AND id = $2 AND (owner = $3 OR $4 = 1) AND deleted = 1 AND secret_ref <> ''")
                .bind(workspace).bind(id).bind(actor).bind(i64::from(admin)).fetch_optional(&mut *tx).await?;
            row.as_ref().map(|r| r.try_get("secret_ref")).transpose()?
        };
        tx.commit().await?;
        Ok(secret_ref)
    }

    pub async fn finish_delete(&self, workspace: &str, id: &str) -> Result<(), DbError> {
        sqlx::query("UPDATE connections SET secret_ref = '' WHERE workspace = $1 AND id = $2 AND deleted = 1")
            .bind(workspace).bind(id).execute(self.db.pool()).await?;
        Ok(())
    }
}
