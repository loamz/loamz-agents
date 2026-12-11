//! Agents: what a person in a workspace builds (instructions, tools, the catalogs it may read), saved as versions that never change,
//! one of them published for the rest of the workspace to talk to.

mod api;
mod service;

pub use api::{Doc, routes};
