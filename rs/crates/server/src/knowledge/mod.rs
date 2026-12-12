//! Workspace knowledge. A Data import keeps its source rights when it is read from the index.

mod api;
mod import;
mod service;
mod tool;

pub use api::{Doc, routes};
pub use service::{KnowledgeApi, SearchAccess};
pub(crate) use tool::{PageTool, SearchTool};
