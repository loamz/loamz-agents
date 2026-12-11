//! Workspace skill catalog and the tool for an agent's pinned skill versions.

mod api;
mod builtin;
mod markdown;
mod run;

pub use api::{Doc, routes};
pub(crate) use run::{for_run, resolve};
