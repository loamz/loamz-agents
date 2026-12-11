use std::{
    ops::{Deref, DerefMut},
    sync::Once,
};

use sqlx::{
    Any, AnyConnection, AnyPool, Transaction,
    any::{AnyPoolOptions, install_default_drivers},
};

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("unsupported database url (use sqlite: or postgres:)")]
    Unsupported,
}

static DRIVERS: Once = Once::new();

/// The connection pool, migrated.
#[derive(Clone)]
pub struct Db {
    pool: AnyPool,
}

impl Db {
    /// Connects to `sqlite:path?mode=rwc` or `postgres://...` and applies the migrations.
    pub async fn connect(url: &str) -> Result<Self, DbError> {
        DRIVERS.call_once(install_default_drivers);
        let sqlite = url.starts_with("sqlite:");
        let postgres = url.starts_with("postgres:") || url.starts_with("postgresql:");
        // A build without a database's feature does not have its code, so its address is refused here rather than failing later.
        if (sqlite && !cfg!(feature = "sqlite"))
            || (postgres && !cfg!(feature = "postgres"))
            || (!sqlite && !postgres)
        {
            return Err(DbError::Unsupported);
        }
        // SQLite takes one writer at a time: one connection avoids "database is locked" inside the server. Another process on the same
        // file (a backup, a second start) can still hold it for a moment, so a write waits up to 30 s for it instead of failing at once,
        // and WAL lets readers go on while one writes.
        let pool = AnyPoolOptions::new()
            .max_connections(if sqlite { 1 } else { 8 })
            .after_connect(move |conn, _| {
                Box::pin(async move {
                    if sqlite {
                        sqlx::query("PRAGMA busy_timeout = 30000")
                            .execute(&mut *conn)
                            .await?;
                        sqlx::query("PRAGMA journal_mode = WAL")
                            .execute(&mut *conn)
                            .await?;
                    }
                    Ok(())
                })
            })
            .connect(url)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    /// For tests against a real `PostgreSQL`: a schema of its own in the database at `url`, so tests side by side do not meet. The
    /// schema is left behind; point the tests at a throw-away database.
    pub async fn connect_scratch(url: &str) -> Result<Self, DbError> {
        let schema = format!("t{}", uuid::Uuid::new_v4().simple());
        let admin = Self::connect(url).await?;
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(admin.pool())
            .await?;
        let sep = if url.contains('?') { '&' } else { '?' };
        Self::connect(&format!("{url}{sep}options=-csearch_path%3D{schema}")).await
    }

    /// Begins an audited change to a workspace, holding the workspace's lock until it ends.
    pub(crate) async fn change(&self, workspace: &str) -> Result<Change, DbError> {
        let mut tx = self.pool.begin().await?;
        // Writing the row is the lock: PostgreSQL makes the next writer of it wait for this transaction (SQLite has one writer anyway).
        sqlx::query("INSERT INTO workspace_locks (workspace, changes) VALUES ($1, 1) ON CONFLICT (workspace) DO UPDATE SET changes = workspace_locks.changes + 1")
            .bind(workspace)
            .execute(&mut *tx)
            .await?;
        Ok(Change {
            tx,
            workspace: workspace.to_owned(),
        })
    }

    #[must_use]
    pub fn pool(&self) -> &AnyPool {
        &self.pool
    }
}

/// A transaction that holds a workspace's lock. Only such a change can write to the audit trail.
pub(crate) struct Change {
    tx: Transaction<'static, Any>,
    workspace: String,
}

impl Change {
    pub(crate) fn workspace(&self) -> &str {
        &self.workspace
    }

    pub(crate) async fn commit(self) -> Result<(), sqlx::Error> {
        self.tx.commit().await
    }
}

impl Deref for Change {
    type Target = AnyConnection;

    fn deref(&self) -> &AnyConnection {
        &self.tx
    }
}

impl DerefMut for Change {
    fn deref_mut(&mut self) -> &mut AnyConnection {
        &mut self.tx
    }
}
