//! The outside systems a workspace is connected to. The database keeps where a secret is, never the secret itself.

use sqlx::{AnyConnection, AssertSqlSafe, Row, any::AnyRow};

use crate::{Db, DbError, audit, clock::now_ms};

#[derive(Clone, Debug)]
pub struct Connection {
    pub id: String,
    pub workspace: String,
    pub kind: String,
    pub name: String,
    pub address: String,
    pub secret_ref: String, // Empty when it has no secret
    pub owner: String,
    pub created_ms: i64,
}

pub struct NewConnection<'a> {
    pub id: &'a str,
    pub workspace: &'a str,
    pub kind: &'a str,
    pub name: &'a str,
    pub address: &'a str,
    pub secret_ref: &'a str,
    pub owner: &'a str,
}

pub enum ConnectionCreated {
    Done(Connection),
    NameTaken,
    AddressTaken, // The workspace is connected to the same system already
}

/// A connection that is gone, and what is left to clean up.
pub struct ConnectionDeleted {
    pub secret_ref: String, // Empty when there is no secret to destroy
}

#[derive(Clone)]
pub struct Connections {
    db: Db,
}

const COLUMNS: &str = "id, workspace, kind, name, address, secret_ref, owner, created_ms";

fn connection_from_row(row: &AnyRow) -> Result<Connection, DbError> {
    Ok(Connection {
        id: row.try_get("id")?,
        workspace: row.try_get("workspace")?,
        kind: row.try_get("kind")?,
        name: row.try_get("name")?,
        address: row.try_get("address")?,
        secret_ref: row.try_get("secret_ref")?,
        owner: row.try_get("owner")?,
        created_ms: row.try_get("created_ms")?,
    })
}

async fn address_is_taken(
    tx: &mut AnyConnection,
    new: &NewConnection<'_>,
) -> Result<bool, DbError> {
    let same = sqlx::query(
        "SELECT id FROM connections WHERE workspace = $1 AND kind = $2 AND address = $3 AND deleted = 0",
    )
    .bind(new.workspace)
    .bind(new.kind)
    .bind(new.address)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(same.is_some())
}

impl Connections {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    #[must_use]
    pub fn new_id() -> String {
        crate::clock::new_id()
    }

    pub async fn list(&self, workspace: &str) -> Result<Vec<Connection>, DbError> {
        let sql = format!(
            "SELECT {COLUMNS} FROM connections WHERE workspace = $1 AND deleted = 0 ORDER BY name"
        );
        let rows = sqlx::query(AssertSqlSafe(sql))
            .bind(workspace)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter().map(connection_from_row).collect()
    }

    pub async fn get(&self, workspace: &str, id: &str) -> Result<Option<Connection>, DbError> {
        let sql = format!(
            "SELECT {COLUMNS} FROM connections WHERE workspace = $1 AND id = $2 AND deleted = 0"
        );
        let row = sqlx::query(AssertSqlSafe(sql))
            .bind(workspace)
            .bind(id)
            .fetch_optional(self.db.pool())
            .await?;
        row.as_ref().map(connection_from_row).transpose()
    }

    /// The workspaces that are connected to one system.
    pub async fn workspaces_connected_to(
        &self,
        kind: &str,
        address: &str,
    ) -> Result<Vec<String>, DbError> {
        let rows = sqlx::query("SELECT DISTINCT workspace FROM connections WHERE kind = $1 AND address = $2 AND deleted = 0")
            .bind(kind)
            .bind(address)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter()
            .map(|row| row.try_get("workspace").map_err(DbError::from))
            .collect()
    }

    pub async fn create(&self, new: &NewConnection<'_>) -> Result<ConnectionCreated, DbError> {
        let created_ms = now_ms();
        // Under the workspace's lock, so that two people cannot both find the address free.
        let mut tx = self.db.change(new.workspace).await?;
        if address_is_taken(&mut tx, new).await? {
            return Ok(ConnectionCreated::AddressTaken);
        }

        let inserted = sqlx::query("INSERT INTO connections (id, workspace, kind, name, address, secret_ref, owner, created_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (workspace, name) DO NOTHING")
            .bind(new.id)
            .bind(new.workspace)
            .bind(new.kind)
            .bind(new.name)
            .bind(new.address)
            .bind(new.secret_ref)
            .bind(new.owner)
            .bind(created_ms)
            .execute(&mut *tx)
            .await?;
        if inserted.rows_affected() == 0 {
            return Ok(ConnectionCreated::NameTaken);
        }

        let detail = format!("{} {}", new.kind, new.name);
        audit::record(
            &mut tx,
            created_ms,
            new.owner,
            "connection.create",
            new.id,
            &detail,
        )
        .await?;
        tx.commit().await?;
        Ok(ConnectionCreated::Done(Connection {
            id: new.id.into(),
            workspace: new.workspace.into(),
            kind: new.kind.into(),
            name: new.name.into(),
            address: new.address.into(),
            secret_ref: new.secret_ref.into(),
            owner: new.owner.into(),
            created_ms,
        }))
    }

    /// Records where the connection's new secret is, or with an empty reference that it has none. Returns where the old one was.
    pub async fn replace_secret(
        &self,
        workspace: &str,
        id: &str,
        secret_ref: &str,
        by: &str,
    ) -> Result<Option<String>, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let old = sqlx::query(
            "SELECT secret_ref FROM connections WHERE workspace = $1 AND id = $2 AND deleted = 0",
        )
        .bind(workspace)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(old) = old else { return Ok(None) };

        sqlx::query("UPDATE connections SET secret_ref = $1 WHERE id = $2")
            .bind(secret_ref)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let action = if secret_ref.is_empty() {
            "connection.secret.remove"
        } else {
            "connection.secret.set"
        };
        audit::record(&mut tx, now_ms(), by, action, id, "").await?;
        tx.commit().await?;
        Ok(Some(old.try_get("secret_ref")?))
    }

    /// Hides the connection before its secret is destroyed, and says so in the audit. Asked again, it returns a secret that could not be
    /// destroyed the first time.
    ///
    /// Its name stays taken, so that an old version of an agent is not led to another server of the same name. `free_name` gives the name
    /// back: for the kinds a workspace has one of.
    pub async fn delete(
        &self,
        workspace: &str,
        id: &str,
        free_name: bool,
        by: &str,
    ) -> Result<Option<ConnectionDeleted>, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let hidden = sqlx::query("UPDATE connections SET deleted = 1, address = '', name = CASE WHEN $1 = 1 THEN id ELSE name END WHERE workspace = $2 AND id = $3 AND deleted = 0 RETURNING secret_ref")
            .bind(i64::from(free_name))
            .bind(workspace)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;

        let found = if hidden.is_some() {
            audit::record(&mut tx, now_ms(), by, "connection.delete", id, "").await?;
            hidden
        } else {
            sqlx::query("SELECT secret_ref FROM connections WHERE workspace = $1 AND id = $2 AND deleted = 1 AND secret_ref <> ''")
                .bind(workspace)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
        };
        tx.commit().await?;
        found
            .map(|row| {
                Ok(ConnectionDeleted {
                    secret_ref: row.try_get("secret_ref")?,
                })
            })
            .transpose()
    }

    /// The secret of a deleted connection is destroyed.
    pub async fn finish_delete(&self, workspace: &str, id: &str) -> Result<(), DbError> {
        sqlx::query("UPDATE connections SET secret_ref = '' WHERE workspace = $1 AND id = $2 AND deleted = 1")
            .bind(workspace)
            .bind(id)
            .execute(self.db.pool())
            .await?;
        Ok(())
    }
}
