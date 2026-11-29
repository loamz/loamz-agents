//! What a workspace may spend on models: tokens over a rolling 30 days. Anyone in the workspace sees the limit and what is left; an
//! admin sets it. A run that would pass the limit is refused before it starts.

use axum::{Json, extract::State};
use loamz_agents_stores::WINDOW_MS;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
};

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(Serialize, ToSchema)]
struct BudgetView {
    /// The most tokens the workspace may use in the window; absent when it is not limited.
    limit_tokens: Option<i64>,
    /// Tokens used in the window, with what runs that are going hold back.
    used_tokens: i64,
    window_days: i64,
}

#[derive(Deserialize, ToSchema)]
struct NewBudget {
    /// The most tokens the workspace may use in 30 days; null takes the limit away.
    limit_tokens: Option<i64>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/budget", operation_id = "budget_get", tag = "governance", params(WorkspacePath),
    summary = "What the workspace may spend and what it has spent.",
    responses(
        (status = 200, description = "The budget.", body = BudgetView),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn get(State(app): State<Shared>, m: Member) -> Result<Json<BudgetView>> {
    let usage = app.budgets.usage(&m.ws).await?;
    Ok(Json(BudgetView {
        limit_tokens: usage.limit,
        used_tokens: usage.used,
        window_days: WINDOW_MS / (24 * 60 * 60 * 1000),
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/budget", operation_id = "budget_set", tag = "governance", params(WorkspacePath), request_body = NewBudget,
    summary = "Sets or takes away the workspace's limit. Admins only.",
    responses(
        (status = 200, description = "The budget now.", body = BudgetView),
        (status = 400, description = "The limit is not a positive number.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person administers.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn set(
    State(app): State<Shared>,
    m: Member,
    body: axum::body::Bytes,
) -> Result<Json<BudgetView>> {
    if !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    let req: NewBudget = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    if req.limit_tokens.is_some_and(|t| t < 1) {
        return Err(Error::Invalid("a limit is 1 token or more".into()));
    }
    app.budgets
        .set(&m.ws, &m.caller.subject, req.limit_tokens)
        .await?;
    get(State(app), m).await
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/budget", get)
        .put("/api/v1/workspaces/{ws}/budget", set)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(get, set), components(schemas(Problem)))]
pub struct Doc;
