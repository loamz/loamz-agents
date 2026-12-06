//! Running a query over tabular data. The query is a contract (`TableCompute`): tables in, SQL, a table out. An engine is an adapter,
//! each one behind its own cargo feature and off by default, so a build that does not ask for one does not contain it. Pure: no
//! database, no web, no vendor in this file.

mod table;

#[cfg(feature = "polars")]
pub mod polars_engine;

use async_trait::async_trait;

pub use table::{Column, Table, Values};

/// Why a query did not give a table. The text may be shown to the person who asked.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ComputeError {
    /// The tables handed in are not well formed (columns of different lengths, a name used twice).
    #[error("invalid table: {0}")]
    Invalid(String),
    /// The engine refused or failed the query (unknown column, bad SQL).
    #[error("query failed: {0}")]
    Query(String),
    /// The answer has a column type this contract does not carry yet.
    #[error("unsupported column type: {0}")]
    Unsupported(String),
}

/// One question: the tables it may read, each under the name the SQL uses, and the SQL.
#[derive(Clone, Debug)]
pub struct Query {
    pub tables: Vec<(String, Table)>,
    pub sql: String,
}

#[async_trait]
pub trait TableCompute: Send + Sync {
    /// The engine's name, for logs and for choosing between adapters.
    fn engine(&self) -> &'static str;

    /// Runs the SQL over the tables and returns the answer. Nothing is written anywhere.
    async fn run(&self, query: Query) -> Result<Table, ComputeError>;
}
