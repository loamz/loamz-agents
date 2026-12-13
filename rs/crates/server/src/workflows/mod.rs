//! Workflows: steps that need other steps, run by agents or waiting for a person to approve. A workflow is saved as versions that never
//! change, one published; a run starts from a version and keeps its own copy, so changing the workflow does not change what is running.

mod api;
mod service;
mod tool_access;
mod views;

pub(crate) use service::visible;

/// The routes of workflows: themselves, their runs and which versions may use tools.
#[must_use]
pub fn routes() -> crate::http::Routes {
    api::routes().merge(tool_access::routes())
}

/// This area's part of the `OpenAPI` document.
#[must_use]
pub fn doc() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi as _;
    let mut doc = api::Doc::openapi();
    doc.merge(tool_access::Doc::openapi());
    doc
}
