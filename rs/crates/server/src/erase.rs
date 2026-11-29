//! Erasing a person from a workspace: their own right, and an admin's duty when they ask.

use axum::{Json, body::Bytes, extract::State};
use loamz_agents_stores::{ERASED, Erasure};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
};

const MAX_SUBJECT: usize = 128;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(Deserialize, ToSchema)]
struct EraseRequest {
    /// The person (their Keycloak subject).
    subject: String,
}

#[derive(Serialize, ToSchema)]
struct EraseReport {
    /// Conversations whose messages were deleted.
    conversations: i64,
    /// Workflow runs whose input and outputs were deleted.
    workflow_runs: i64,
    /// Agents and workflows never published, deleted.
    agents_deleted: i64,
    workflows_deleted: i64,
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/erasures", operation_id = "erasures_create", tag = "governance", params(WorkspacePath), request_body = EraseRequest,
    summary = "Erase a person from the workspace: what they said goes, what the workspace keeps loses their name. Admins, or the person themselves.",
    description = "Cannot be undone. Run records keep their token counts, and the audit trail is not rewritten. If one of their conversations is still being answered it is told to stop and the answer is 409: ask again.",
    responses(
        (status = 200, description = "Erased.", body = EraseReport),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The person may not erase that subject here.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Something of theirs is still running; it was told to stop.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn erase(State(app): State<Shared>, m: Member, body: Bytes) -> Result<Json<EraseReport>> {
    let req: EraseRequest = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    let subject = req.subject.as_str();
    if subject.is_empty() || subject.len() > MAX_SUBJECT || subject == ERASED {
        return Err(Error::Invalid("name a person's subject".into()));
    }
    if subject != m.caller.subject && !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    // The files of their conversations first: once erased, the conversations no longer say whose they were.
    for thread in app.threads.list(&m.ws, subject).await? {
        crate::code::forget(&app, &m.ws, &thread.id).await?;
    }
    match app.eraser.erase(&m.ws, subject, &m.caller.subject).await? {
        Erasure::Done(done) => Ok(Json(EraseReport {
            conversations: done.conversations,
            workflow_runs: done.workflow_runs,
            agents_deleted: done.agents_deleted,
            workflows_deleted: done.workflows_deleted,
        })),
        Erasure::Busy => Err(Error::Conflict(
            "a conversation of theirs is still being answered; it was told to stop, ask again"
                .into(),
        )),
    }
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new().post("/api/v1/workspaces/{ws}/erasures", erase)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(erase), components(schemas(Problem)))]
pub struct Doc;
