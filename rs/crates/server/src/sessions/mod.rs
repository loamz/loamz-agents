//! Conversations with agents: what a person sees of them and sends to them, the one stream of what happens in each, and how an agent is
//! made ready to answer.

mod agent;
mod attach;
mod conversations;
mod decisions;
mod elsewhere;
mod live;
mod messages;
mod sign_ins;
mod view_file;

pub use agent::start;
pub use elsewhere::Peers;
pub use sign_ins::SignIns;

use loamz_agents_stores::SessionRow;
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
    doc.merge(messages::Doc::openapi());
    doc.merge(live::Doc::openapi());
    doc.merge(decisions::Doc::openapi());
    doc
}

#[must_use]
pub fn routes() -> Routes {
    conversations::routes()
        .merge(messages::routes())
        .merge(live::routes())
        .merge(decisions::routes())
}
