//! The stores' integration tests, one binary.
#![allow(clippy::expect_used)]

mod always_on;
mod chats;
mod concurrent;
mod connections;
mod imports;
mod memory;
mod records;
mod recovery;
mod runs;
mod runtime;
mod search;
mod sessions;
mod stage;
mod tasks;
mod upgrade;

use loamz_agents_stores::Db;

/// A new database for one test: `PostgreSQL` when `LOAMZ_TEST_POSTGRES` names a server, otherwise a file.
pub(crate) async fn db() -> Db {
    if let Ok(url) = std::env::var("LOAMZ_TEST_POSTGRES") {
        return Db::connect_scratch(&url).await.expect("connect");
    }
    let dir = std::env::temp_dir().join(format!("loamz-agents-stores-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    // Tests run at once and two can read the same time from the clock, so the name is random.
    let file = dir.join(format!("{}.db", uuid::Uuid::new_v4()));
    Db::connect_scratch(&format!("sqlite:{}?mode=rwc", file.display()))
        .await
        .expect("connect")
}
