//! What a person has to decide, whoever asks: an agent before it does something or does it again, and a workflow before it goes on. All
//! of it is listed here and decided here.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use loamz_agents_stores::{ApprovalDecision, DecisionResult, PendingApproval};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    sessions::elsewhere,
    state::Shared,
};

const MAX_COMMENT: usize = 2000;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct ApprovalPath {
    ws: String,
    /// The question's id.
    id: String,
}

/// A question that waits for an answer. It is asked in a conversation or in a step of a workflow run.
#[derive(Serialize, ToSchema)]
#[schema(as = Approval)]
pub(crate) struct ApprovalView {
    /// Answer it with `POST /approvals/{id}`.
    id: String,
    question: String,
    waiting_since_ms: i64,
    /// The call that an agent wants to make; left out when the workflow itself asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    call: Option<CallView>,
    /// The conversation it is asked in.
    #[serde(skip_serializing_if = "Option::is_none")]
    conversation_id: Option<String>,
    /// The step that waits for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<StepView>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApprovalCall)]
struct CallView {
    tool: String,
    arguments: Value,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApprovalStep)]
struct StepView {
    run_id: String,
    workflow_name: String,
    step_id: String,
    started_by: String,
}

impl From<PendingApproval> for ApprovalView {
    fn from(approval: PendingApproval) -> Self {
        let step = approval.step.map(|step| StepView {
            run_id: step.run,
            workflow_name: step.workflow,
            step_id: step.step,
            started_by: step.started_by,
        });
        // The session of a step is the workflow's own business: nobody can open it.
        let conversation = approval.call.as_ref().filter(|_| step.is_none());
        Self {
            id: approval.id,
            question: approval.question,
            waiting_since_ms: approval.created_ms,
            conversation_id: conversation.map(|call| call.session.clone()),
            call: approval.call.map(|call| CallView {
                tool: call.tool,
                arguments: call.arguments,
            }),
            step,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct ApprovalList {
    items: Vec<ApprovalView>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ApprovalDecision)]
struct Answer {
    approve: bool,
    /// Why, at most 2000 characters. The answer of a workflow's approval step keeps it, for the steps behind it to use.
    #[serde(default)]
    comment: String,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/approvals", operation_id = "approvals_list", tag = "approvals", params(WorkspacePath),
    summary = "What waits for the caller to decide: in their conversations, in runs they started and in workflows they made.",
    responses((status = 200, description = "The questions, oldest first.", body = ApprovalList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<ApprovalList>> {
    let waiting = app.approvals.waiting_for(&m.ws, &m.caller.subject).await?;
    let items = waiting.into_iter().map(ApprovalView::from).collect();
    Ok(Json(ApprovalList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/approvals/{id}", operation_id = "approvals_decide", tag = "approvals", params(ApprovalPath), request_body = Answer,
    summary = "Approve or refuse.",
    description = "Approving runs exactly the call that was asked about, once, or lets the workflow go on. A refused step of a workflow fails, and the steps behind it are skipped.",
    responses(
        (status = 204, description = "Decided."),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "There is no such question for the person.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It was decided before, or what asked was stopped.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn decide(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    parts: Parts,
    body: Bytes,
) -> Result<Response> {
    let answer: Answer = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    if answer.comment.chars().count() > MAX_COMMENT {
        return Err(Error::Invalid(format!(
            "a comment is at most {MAX_COMMENT} characters"
        )));
    }
    let person = &m.caller.subject;
    let approval = app.approvals.find(&m.ws, person, &id).await?;
    let approval = ApprovalView::from(approval.ok_or(Error::NotFound)?);
    if let Some(conversation) = &approval.conversation_id
        && let Some(there) = elsewhere(&app, &m, conversation, &parts, body).await?
    {
        return Ok(there);
    }
    let decision = ApprovalDecision {
        by: person,
        yes: answer.approve,
        comment: answer.comment.trim(),
        server: app.runtime.server(),
    };
    match app.approvals.decide(&m.ws, &id, &decision).await? {
        DecisionResult::Recorded => Ok(StatusCode::NO_CONTENT.into_response()),
        DecisionResult::AlreadyDecided => Err(Error::Conflict("it does not wait any more".into())),
        DecisionResult::NotFound => Err(Error::NotFound),
    }
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/approvals", list)
        .post("/api/v1/workspaces/{ws}/approvals/{id}", decide)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(list, decide), components(schemas(Problem)))]
pub struct Doc;
