//! Conversations with agents: what a person sees of them and sends to them, the one stream of what happens in each, and how an agent is
//! made ready to answer.

mod access;
mod agent;
mod always_on;
mod ask_agent;
mod attach;
mod conversations;
mod elsewhere;
mod live;
mod messages;
mod service;
mod sign_ins;
mod view_file;
mod views;

pub(crate) use access::{Need, always_on_agent};

pub(crate) use agent::AgentTurnExecutor;
pub use elsewhere::Peers;
pub(crate) use elsewhere::{elsewhere, elsewhere_for};
pub(crate) use messages::stop_answer;
pub use sign_ins::SignIns;

use utoipa::{IntoParams, OpenApi as _};

use crate::http::Routes;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct SessionPath {
    ws: String,
    /// The conversation's id.
    id: String,
}

/// This area's part of the `OpenAPI` document.
#[must_use]
pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut doc = conversations::Doc::openapi();
    doc.merge(always_on::Doc::openapi());
    doc.merge(messages::Doc::openapi());
    doc.merge(live::Doc::openapi());
    doc
}

#[must_use]
pub fn routes() -> Routes {
    conversations::routes()
        .merge(always_on::routes())
        .merge(messages::routes())
        .merge(live::routes())
}
