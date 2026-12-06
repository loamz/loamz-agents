use loamz_agents_compute::{Column, ComputeError, Table, Values};

#[test]
fn a_table_needs_columns_of_one_length() {
    let err = Table::new(vec![
        Column::new("a", Values::Int(vec![Some(1)])),
        Column::new("b", Values::Int(vec![])),
    ]);
    assert!(matches!(err, Err(ComputeError::Invalid(_))), "{err:?}");
}

#[test]
fn a_table_needs_distinct_names() {
    let err = Table::new(vec![
        Column::new("a", Values::Bool(vec![])),
        Column::new("a", Values::Bool(vec![])),
    ]);
    assert_eq!(
        err,
        Err(ComputeError::Invalid("column `a` appears twice".into()))
    );
}

#[test]
fn rows_and_lookup() -> Result<(), ComputeError> {
    let t = Table::new(vec![Column::new("n", Values::Int(vec![Some(1), None]))])?;
    assert_eq!(t.rows(), 2);
    assert!(t.column("n").is_some() && t.column("x").is_none());
    Ok(())
}
