//! AG-UI (protocol 1.0): how a developer's own app talks to a deployment, for its customers. The app's server comes with a key of the
//! deployment and names its customer; the conversations, the agent and its tools are this server's, as they are for everyone else.

mod api;
mod door;
mod input;
mod resume;
mod stream;
mod translate;

use utoipa::OpenApi as _;

use crate::http::Routes;

#[must_use]
pub fn routes() -> Routes {
    api::routes()
}

/// This area's part of the `OpenAPI` document.
#[must_use]
pub fn doc() -> utoipa::openapi::OpenApi {
    api::Doc::openapi()
}
