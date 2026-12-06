//! A small table that every engine can read and write: named columns of one type each, with missing values.

use crate::ComputeError;

/// The values of one column. Only the types every engine agrees on; more are added when something needs them.
#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    Bool(Vec<Option<bool>>),
    Int(Vec<Option<i64>>),
    Float(Vec<Option<f64>>),
    Text(Vec<Option<String>>),
}

impl Values {
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Values::Bool(v) => v.len(),
            Values::Int(v) => v.len(),
            Values::Float(v) => v.len(),
            Values::Text(v) => v.len(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    pub values: Values,
}

impl Column {
    #[must_use]
    pub fn new(name: &str, values: Values) -> Column {
        Column {
            name: name.to_owned(),
            values,
        }
    }
}

/// Columns of the same length with different names.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    columns: Vec<Column>,
}

impl Table {
    /// # Errors
    /// `Invalid` when the columns differ in length or two share a name.
    pub fn new(columns: Vec<Column>) -> Result<Table, ComputeError> {
        let rows = columns.first().map_or(0, |c| c.values.len());
        for (i, column) in columns.iter().enumerate() {
            if column.values.len() != rows {
                return Err(ComputeError::Invalid(format!(
                    "column `{}` has {} rows, `{}` has {rows}",
                    column.name,
                    column.values.len(),
                    columns[0].name
                )));
            }
            if columns[..i].iter().any(|c| c.name == column.name) {
                return Err(ComputeError::Invalid(format!(
                    "column `{}` appears twice",
                    column.name
                )));
            }
        }
        Ok(Table { columns })
    }

    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    #[must_use]
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name == name)
    }

    #[must_use]
    pub fn rows(&self) -> usize {
        self.columns.first().map_or(0, |c| c.values.len())
    }
}
