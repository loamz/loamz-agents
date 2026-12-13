use std::{
    ops::{Deref, DerefMut},
    sync::Once,
};

use loamz_agents_runtime::{Bell, Lane};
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
    #[error("a stored value cannot be read or written: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported database url (use sqlite: or postgres:)")]
    Unsupported,
}

static DRIVERS: Once = Once::new();

/// Where `PostgreSQL` passes on that there is work, to every server on the database.
pub(crate) const CHANNEL: &str = "loamz_agents_work";
/// What is passed on when a task has to stop; otherwise it is the lane that has work.
pub(crate) const STOP: &str = "stop";

/// The two databases, where what they say or can do differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Engine {
    Sqlite,
    Postgres,
}

impl Engine {
    /// The database's own clock, in milliseconds. Leases and due times are only ever compared with it.
    pub(crate) const fn now(self) -> &'static str {
        match self {
            Self::Sqlite => "CAST(unixepoch('subsec') * 1000 AS BIGINT)",
            Self::Postgres => "CAST(EXTRACT(EPOCH FROM clock_timestamp()) * 1000 AS BIGINT)",
        }
    }

    /// Leaves rows alone that another server is just taking (`SQLite` has one writer).
    pub(crate) const fn skip_locked(self) -> &'static str {
        match self {
            Self::Sqlite => "",
            Self::Postgres => "FOR UPDATE OF t SKIP LOCKED",
        }
    }
}

/// The connection pool, migrated.
#[derive(Clone)]
pub struct Db {
    pool: AnyPool,
    pub(crate) engine: Engine,
    pub(crate) bell: Bell,
    /// Kept for the connection that listens to the other servers.
    #[cfg(feature = "postgres")]
    pub(crate) url: std::sync::Arc<str>,
}

impl Db {
    /// Connects to `sqlite:path?mode=rwc` or `postgres://...` and applies the migrations.
    pub async fn connect(url: &str) -> Result<Self, DbError> {
        Self::open(url, 8, false).await
    }

    async fn open(url: &str, connections: u32, scratch: bool) -> Result<Self, DbError> {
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
            .max_connections(if sqlite { 1 } else { connections })
            .after_connect(move |conn, _| {
                Box::pin(async move {
                    if sqlite {
                        sqlx::query("PRAGMA busy_timeout = 30000")
                            .execute(&mut *conn)
                            .await?;
                        sqlx::query("PRAGMA journal_mode = WAL")
                            .execute(&mut *conn)
                            .await?;
                        if scratch {
                            sqlx::query("PRAGMA synchronous = OFF")
                                .execute(&mut *conn)
                                .await?;
                        }
                    }
                    Ok(())
                })
            })
            .connect(url)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self {
            pool,
            engine: if sqlite {
                Engine::Sqlite
            } else {
                Engine::Postgres
            },
            bell: Bell::default(),
            #[cfg(feature = "postgres")]
            url: url.into(),
        })
    }

    /// Says that a lane has work, once the transaction is committed: to every server on `PostgreSQL`, to this one on `SQLite` (there is
    /// no other, and its only connection is free again when the transaction is over).
    pub(crate) async fn ring(&self, tx: &mut AnyConnection, lane: Lane) -> Result<(), sqlx::Error> {
        match self.engine {
            Engine::Sqlite => self.bell.ring(lane),
            Engine::Postgres => notify(tx, lane.as_str()).await?,
        }
        Ok(())
    }

    /// Says that a running task has to stop, like `ring`.
    pub(crate) async fn ring_stop(&self, tx: &mut AnyConnection) -> Result<(), sqlx::Error> {
        match self.engine {
            Engine::Sqlite => self.bell.ring_stop(),
            Engine::Postgres => notify(tx, STOP).await?,
        }
        Ok(())
    }

    /// For tests. On `SQLite`, a file that is not waited for: a test does not outlive a power cut, and after a build the disk can be
    /// busy for longer than a test waits. On `PostgreSQL`, a schema of its own in the database at `url`, so tests side by side do not
    /// meet; it is left behind, so point the tests at a throw-away database. They share only what extensions add to `public`.
    pub async fn connect_scratch(url: &str) -> Result<Self, DbError> {
        if url.starts_with("sqlite:") {
            return Self::open(url, 1, true).await;
        }
        let schema = format!("t{}", uuid::Uuid::new_v4().simple());
        let admin = Self::open(url, 1, true).await?;
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(admin.pool())
            .await?;
        admin.pool().close().await;
        let sep = if url.contains('?') { '&' } else { '?' };
        // Few, because many tests run at once.
        let url = format!("{url}{sep}options=-csearch_path%3D{schema}%2Cpublic");
        Self::open(&url, 3, true).await
    }

    /// Begins an audited change to a workspace, holding the workspace's lock until it ends.
    pub(crate) async fn change(&self, workspace: &str) -> Result<Change, DbError> {
        Ok(Self::lock(self.pool.begin().await?, workspace).await?)
    }

    /// Turns a transaction into an audited change. Take the lock after the task that is held and before anything else that another
    /// change of the workspace may want.
    pub(crate) async fn lock(
        mut tx: Transaction<'static, Any>,
        workspace: &str,
    ) -> Result<Change, sqlx::Error> {
        sqlx::query(LOCK).bind(workspace).execute(&mut *tx).await?;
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

/// Writing the row is the lock: `PostgreSQL` makes the next writer of it wait for this transaction (`SQLite` has one writer anyway).
const LOCK: &str = "INSERT INTO workspace_locks (workspace, changes) VALUES ($1, 1) ON CONFLICT (workspace) DO UPDATE SET changes = workspace_locks.changes + 1";

async fn notify(tx: &mut AnyConnection, what: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT CAST(pg_notify($1, $2) AS TEXT)")
        .bind(CHANNEL)
        .bind(what)
        .execute(tx)
        .await?;
    Ok(())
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
