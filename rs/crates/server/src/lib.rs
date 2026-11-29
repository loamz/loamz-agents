//! The Loamz Agents REST API.

pub mod auth;
pub mod error;
pub mod http;
pub mod openapi;
pub mod state;
pub mod threads;

use axum::{Router, http::StatusCode, routing::get};
use http::Routes;
use state::Shared;

/// Every route the server has. A test holds this list to the `OpenAPI` document.
#[must_use]
pub fn routes() -> Routes {
    threads::routes()
}

/// The router, with the state it serves.
pub fn router(app: Shared) -> Router {
    let (api, _) = routes().into_parts();
    api.route("/healthz", get(|| async { StatusCode::OK }))
        .with_state(app)
}
