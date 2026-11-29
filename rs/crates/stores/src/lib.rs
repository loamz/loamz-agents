//! What Loamz Agents keeps. One implementation for `SQLite` and `PostgreSQL`: the SQL is written once, in the subset both accept.
//! Every read and write of a person's conversation names the workspace and the person: another person's thread is "not found".

mod agents;
mod audit;
mod clock;
mod db;
mod threads;

pub use agents::{Agent, AgentVersion, Agents, NewVersion, Saved};
pub use audit::{Audit, Entry};
pub use db::{Db, DbError};
pub use threads::{
    Busy, Event, Finished, RunAgent, RunStart, StoredMessage, TERMINAL, Thread, Threads,
};
