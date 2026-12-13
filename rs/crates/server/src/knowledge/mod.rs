//! Workspace knowledge. What was imported from a volume keeps the rights of the original when it is read from the index.

mod api;
mod import;
mod imports_api;
mod service;
mod tool;

pub(crate) use import::ImportFileExecutor;
pub use service::KnowledgeApi;
pub(crate) use tool::{DESCRIPTION, NAME, PageTool, SearchTool};

/// The routes of knowledge: collections, documents, search and imports.
#[must_use]
pub fn routes() -> crate::http::Routes {
    api::routes().merge(imports_api::routes())
}

/// This area's part of the `OpenAPI` document.
#[must_use]
pub fn doc() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi as _;
    let mut doc = api::Doc::openapi();
    doc.merge(imports_api::Doc::openapi());
    doc
}
