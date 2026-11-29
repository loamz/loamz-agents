//! What Loamz Agents keeps. One implementation for `SQLite` and `PostgreSQL`: the SQL is written once, in the subset both accept.
//! Every read and write of a person's conversation names the workspace and the person: another person's thread is "not found".

mod db;
mod threads;

pub use db::{Db, DbError};
pub use threads::{Busy, Finished, RunStart, StoredMessage, Thread, Threads};
