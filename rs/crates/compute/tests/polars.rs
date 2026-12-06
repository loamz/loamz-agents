#![cfg(feature = "polars")]

use loamz_agents_compute::polars_engine::Polars;
use loamz_agents_compute::{Column, ComputeError, Query, Table, TableCompute, Values};

fn text(values: &[Option<&str>]) -> Values {
    Values::Text(values.iter().map(|v| v.map(str::to_owned)).collect())
}

fn orders() -> Result<Table, ComputeError> {
    Table::new(vec![
        Column::new(
            "region",
            text(&[
                Some("east"),
                Some("west"),
                Some("east"),
                Some("west"),
                Some("east"),
            ]),
        ),
        Column::new(
            "amount",
            Values::Float(vec![Some(10.0), Some(5.5), Some(2.5), None, Some(7.0)]),
        ),
        Column::new(
            "qty",
            Values::Int(vec![Some(1), Some(2), Some(0), Some(4), Some(3)]),
        ),
    ])
}

fn query(sql: &str, tables: Vec<(&str, Table)>) -> Query {
    Query {
        sql: sql.to_owned(),
        tables: tables.into_iter().map(|(n, t)| (n.to_owned(), t)).collect(),
    }
}

#[tokio::test]
async fn groups_filters_and_sorts() -> Result<(), ComputeError> {
    let answer = Polars
        .run(query(
            "SELECT region, SUM(amount) AS revenue, COUNT(*) AS n FROM orders WHERE qty > 0 GROUP BY region ORDER BY region",
            vec![("orders", orders()?)],
        ))
        .await?;
    let expected = Table::new(vec![
        Column::new("region", text(&[Some("east"), Some("west")])),
        Column::new("revenue", Values::Float(vec![Some(17.0), Some(5.5)])),
        Column::new("n", Values::Int(vec![Some(2), Some(2)])),
    ])?;
    assert_eq!(answer, expected);
    Ok(())
}

#[tokio::test]
async fn joins_two_tables_and_keeps_missing_values() -> Result<(), ComputeError> {
    let owners = Table::new(vec![
        Column::new("region", text(&[Some("east"), Some("west")])),
        Column::new("owner", text(&[Some("ana"), None])),
    ])?;
    let answer = Polars
        .run(query(
            "SELECT owner, region, SUM(qty) AS units FROM orders JOIN owners USING (region) GROUP BY owner, region ORDER BY region",
            vec![("orders", orders()?), ("owners", owners)],
        ))
        .await?;
    assert_eq!(
        answer.column("owner").map(|c| &c.values),
        Some(&text(&[Some("ana"), None]))
    );
    assert_eq!(
        answer.column("units").map(|c| &c.values),
        Some(&Values::Int(vec![Some(4), Some(6)]))
    );
    Ok(())
}

#[tokio::test]
async fn booleans_come_back() -> Result<(), ComputeError> {
    let answer = Polars
        .run(query(
            "SELECT qty > 1 AS big FROM orders",
            vec![("orders", orders()?)],
        ))
        .await?;
    assert_eq!(
        answer.column("big").map(|c| &c.values),
        Some(&Values::Bool(vec![
            Some(false),
            Some(true),
            Some(false),
            Some(true),
            Some(true)
        ]))
    );
    Ok(())
}

#[tokio::test]
async fn a_bad_query_is_an_error_not_a_panic() -> Result<(), ComputeError> {
    for sql in ["SELECT nope FROM orders", "SELECT * FROM missing", "SELEC"] {
        let err = Polars.run(query(sql, vec![("orders", orders()?)])).await;
        assert!(matches!(err, Err(ComputeError::Query(_))), "{sql}: {err:?}");
    }
    Ok(())
}

#[tokio::test]
async fn it_names_itself() {
    assert_eq!(Polars.engine(), "polars");
}
