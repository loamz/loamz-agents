//! The agent loop and the contracts it runs against: what a conversation is made of, the model it asks, and the events a run
//! tells. Pure: no database, no web, no vendor (a test in `tests/layering.rs` of the server crate holds this).

pub mod model;
pub mod run;

pub use model::{Message, Model, ModelError, ModelEvent, ModelRequest, Role, Usage};
pub use run::{Limits, RunEvent, run};
