//! The Polars engine: open-source Polars running in this process (Polars' own SQL on lazy frames). This is not the hosted Nanook
//! service. That one adds `.remote(...)` to the same lazy frame and is a separate adapter if it is ever wanted; its catalog and
//! storage support (our Iceberg REST catalog, R2) was never confirmed.

use async_trait::async_trait;
use polars::prelude::{
    Column as PColumn, DataFrame, DataType, IntoLazy, NamedFrom, PolarsError, Series,
};
use polars::sql::SQLContext;

use crate::{Column, ComputeError, Query, Table, TableCompute, Values};

/// Runs queries with Polars. Holds nothing: every query brings its own tables.
#[derive(Clone, Copy, Debug, Default)]
pub struct Polars;

#[async_trait]
impl TableCompute for Polars {
    fn engine(&self) -> &'static str {
        "polars"
    }

    async fn run(&self, query: Query) -> Result<Table, ComputeError> {
        // Polars computes on the calling thread for as long as it takes; keep that off the async workers.
        tokio::task::spawn_blocking(move || execute(&query))
            .await
            .map_err(|e| ComputeError::Query(format!("the query task stopped: {e}")))?
    }
}

fn execute(query: &Query) -> Result<Table, ComputeError> {
    let mut context = SQLContext::new();
    for (name, table) in &query.tables {
        context.register(name, to_frame(table)?.lazy());
    }
    let frame = context
        .execute(&query.sql)
        .map_err(failed)?
        .collect()
        .map_err(failed)?;
    from_frame(&frame)
}

#[allow(clippy::needless_pass_by_value)] // used as `map_err(failed)`
fn failed(e: PolarsError) -> ComputeError {
    ComputeError::Query(e.to_string())
}

fn to_frame(table: &Table) -> Result<DataFrame, ComputeError> {
    let columns: Vec<PColumn> = table
        .columns()
        .iter()
        .map(|c| {
            let name = c.name.as_str().into();
            match &c.values {
                Values::Bool(v) => Series::new(name, v),
                Values::Int(v) => Series::new(name, v),
                Values::Float(v) => Series::new(name, v),
                Values::Text(v) => Series::new(name, v),
            }
            .into()
        })
        .collect();
    DataFrame::new(table.rows(), columns).map_err(failed)
}

fn from_frame(frame: &DataFrame) -> Result<Table, ComputeError> {
    let mut columns = Vec::new();
    for column in frame.columns() {
        let name = column.name().as_str();
        let values = match column.dtype() {
            DataType::Boolean => Values::Bool(column.bool().map_err(failed)?.iter().collect()),
            dtype if dtype.is_integer() => {
                let ints = column.cast(&DataType::Int64).map_err(failed)?;
                Values::Int(ints.i64().map_err(failed)?.iter().collect())
            }
            dtype if dtype.is_float() => {
                let floats = column.cast(&DataType::Float64).map_err(failed)?;
                Values::Float(floats.f64().map_err(failed)?.iter().collect())
            }
            DataType::String => Values::Text(
                column
                    .str()
                    .map_err(failed)?
                    .iter()
                    .map(|s| s.map(str::to_owned))
                    .collect(),
            ),
            other => return Err(ComputeError::Unsupported(format!("`{name}` is {other}"))),
        };
        columns.push(Column::new(name, values));
    }
    Table::new(columns)
}
