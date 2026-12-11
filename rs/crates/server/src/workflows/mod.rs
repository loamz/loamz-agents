//! Workflows: steps that need other steps, run by agents or waiting for a person to approve. A workflow is saved as versions that never
//! change, one published; a run starts from a version and keeps its own copy, so changing the workflow does not change what is running.

mod api;
mod service;

pub use api::{Doc, routes};
pub(crate) use service::{begin, visible};
