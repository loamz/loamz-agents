//! What a workspace may spend on models: tokens over rolling windows of 5 hours, 7 days and 30 days, each limited or not on its
//! own. Anyone in the workspace sees the limits and what is used; an admin sets them. A run that would pass any of them is refused
//! before it starts.

use axum::{
    Json,
    extract::{Path, State},
};
use loamz_agents_stores::BudgetWindow;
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

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WindowPath {
    ws: String,
    /// `5h`, `week` (7 days) or `month` (30 days).
    window: String,
}

#[derive(Serialize, ToSchema)]
struct WindowView {
    /// `5h`, `week` or `month`.
    window: String,
    /// How long the window is.
    hours: i64,
    /// The most tokens the workspace may use in the window; absent when it is not limited.
    limit_tokens: Option<i64>,
    /// Tokens used in the window, with what runs that are going hold back.
    used_tokens: i64,
}

#[derive(Serialize, ToSchema)]
struct BudgetView {
    /// Every window, shortest first.
    windows: Vec<WindowView>,
}

#[derive(Deserialize, ToSchema)]
struct NewBudget {
    /// The most tokens the workspace may use in the window; null takes the limit away.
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
    view(&app, &m.ws).await
}

async fn view(app: &Shared, ws: &str) -> Result<Json<BudgetView>> {
    let windows = app
        .budgets
        .usage(ws)
        .await?
        .into_iter()
        .map(|u| WindowView {
            window: u.window.key().to_owned(),
            hours: u.window.hours(),
            limit_tokens: u.limit,
            used_tokens: u.used,
        })
        .collect();
    Ok(Json(BudgetView { windows }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/budget/{window}", operation_id = "budget_set", tag = "governance", params(WindowPath), request_body = NewBudget,
    summary = "Sets or takes away the workspace's limit over one window. Admins only.",
    responses(
        (status = 200, description = "The budget now.", body = BudgetView),
        (status = 400, description = "The limit is not a positive number.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such window, or the workspace is not one the person administers.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn set(
    State(app): State<Shared>,
    m: Member,
    Path((_, window)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<Json<BudgetView>> {
    if !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    let window = BudgetWindow::from_key(&window).ok_or(Error::NotFound)?;
    let req: NewBudget = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    if req.limit_tokens.is_some_and(|t| t < 1) {
        return Err(Error::Invalid("a limit is 1 token or more".into()));
    }
    app.budgets
        .set(&m.ws, &m.caller.subject, window, req.limit_tokens)
        .await?;
    view(&app, &m.ws).await
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/budget", get)
        .put("/api/v1/workspaces/{ws}/budget/{window}", set)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(get, set), components(schemas(Problem)))]
pub struct Doc;
