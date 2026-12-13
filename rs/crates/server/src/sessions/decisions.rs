//! What an agent asked a person before it went on: whether it may do something, or whether to do again what may have happened already.

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use loamz_agents_stores::Decision;
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use super::elsewhere::elsewhere;
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct ApprovalPath {
    ws: String,
    /// The question's id, as the conversation says it.
    id: String,
}

#[derive(Deserialize, ToSchema)]
struct Answer {
    approve: bool,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/approvals/{id}", operation_id = "approvals_answer", tag = "sessions", params(ApprovalPath), request_body = Answer,
    summary = "Answer what an agent asks before it goes on.",
    description = "Approving runs exactly the call that was asked about, once. The agent goes on, and its answer comes on the conversation's stream.",
    responses(
        (status = 204, description = "Decided."),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "There is no such question for the person.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It was decided before.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn answer(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    parts: Parts,
    body: Bytes,
) -> Result<Response> {
    let Answer { approve } = super::conversations::parse(&body)?;
    let person = &m.caller.subject;
    let session = app.sessions.asks_in(&m.ws, person, &id).await?;
    let session = session.ok_or(Error::NotFound)?;
    if let Some(there) = elsewhere(&app, &m, &session, &parts, body).await? {
        return Ok(there);
    }
    let here = app.runtime.server();
    match app
        .sessions
        .decide(&m.ws, &id, person, approve, here)
        .await?
    {
        Decision::Taken => Ok(StatusCode::NO_CONTENT.into_response()),
        Decision::Already => Err(Error::Conflict("it was decided before".into())),
        Decision::NotFound => Err(Error::NotFound),
    }
}

pub(super) fn routes() -> Routes {
    Routes::new().post("/api/v1/workspaces/{ws}/approvals/{id}", answer)
}

#[derive(utoipa::OpenApi)]
#[openapi(paths(answer))]
pub(super) struct Doc;
