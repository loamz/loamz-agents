//! Deployments: a version of an agent put in front of a developer's own customers, with what an admin approved, its keys and its limits.
//! Members manage them here; customers reach them through AG-UI (`crate::ag_ui`).

pub(crate) mod agent;
mod api;
mod service;
mod settings;
mod views;

use utoipa::OpenApi as _;

use crate::http::Routes;

#[must_use]
pub fn routes() -> Routes {
    api::routes()
}

/// This area's part of the `OpenAPI` document.
#[must_use]
pub fn doc() -> utoipa::openapi::OpenApi {
    let mut doc = api::Doc::openapi();
    doc.merge(settings::Doc::openapi());
    doc
}
