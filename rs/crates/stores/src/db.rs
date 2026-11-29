use std::sync::Once;

use sqlx::{
    AnyPool,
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
        // SQLite takes one writer at a time: one connection avoids "database is locked".
        let pool = AnyPoolOptions::new()
            .max_connections(if sqlite { 1 } else { 8 })
            .connect(url)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    #[must_use]
    pub fn pool(&self) -> &AnyPool {
        &self.pool
    }
}
