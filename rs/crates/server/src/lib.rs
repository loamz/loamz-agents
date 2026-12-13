//! The Loamz Agents REST API.

pub mod ag_ui;
pub mod agents;
pub mod approvals;
pub mod audit;
pub mod auth;
pub mod budget;
pub mod code;
pub mod connections;
pub mod console;
pub mod deployments;
pub mod erase;
pub mod error;
pub mod events;
pub mod files;
pub mod http;
mod invitations;
pub mod knowledge;
pub mod marketplace;
pub mod member;
pub mod openapi;
mod prepare;
pub mod sessions;
pub mod settings;
pub mod skills;
pub mod spaces;
pub mod startup;
pub mod state;
pub mod tools;
pub mod topics;
pub mod triggers;
pub mod voice;
pub mod web;
pub mod work;
pub mod workflows;

use axum::{Router, http::StatusCode, routing::get};
use http::Routes;
use state::Shared;

/// Every route the server has. A test holds this list to the `OpenAPI` document.
#[must_use]
pub fn routes() -> Routes {
    sessions::routes()
        .merge(agents::routes())
        .merge(workflows::routes())
        .merge(approvals::routes())
        .merge(audit::routes())
        .merge(budget::routes())
        .merge(files::routes())
        .merge(spaces::routes())
        .merge(invitations::routes())
        .merge(skills::routes())
        .merge(erase::routes())
        .merge(topics::routes())
        .merge(triggers::routes())
        .merge(knowledge::routes())
        .merge(connections::routes())
        .merge(marketplace::routes())
        .merge(voice::routes())
        .merge(deployments::routes())
        .merge(ag_ui::routes())
}

/// The router, with the state it serves.
pub fn router(app: Shared) -> Router {
    let (api, _) = routes().into_parts();
    api.route("/healthz", get(|| async { StatusCode::OK }))
        .with_state(app)
}
