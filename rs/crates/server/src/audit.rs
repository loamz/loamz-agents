//! The audit trail of a workspace, read by its admins: who changed what and when, and proof that no entry was altered or removed.

use axum::{
    Json,
    extract::{Query, State},
};
use loamz_agents_stores::Entry as AuditEntry;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
};

const DEFAULT_PAGE: i64 = 100;
const MAX_PAGE: i64 = 500;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct Page {
    /// Entries after this number (0 for the first page).
    #[serde(default)]
    after: i64,
    /// How many to return, at most 500; 100 when not given.
    limit: Option<i64>,
}

/// One change, as it was recorded.
#[derive(Serialize, ToSchema)]
struct EntryView {
    /// Its place in the workspace's chain, from 1.
    seq: i64,
    at_ms: i64,
    /// Who did it (the Keycloak subject).
    actor: String,
    /// What was done, such as `agent.create` or `workflow.approve`.
    action: String,
    /// What it was done to (an id).
    target: String,
    detail: String,
}

fn view(e: AuditEntry) -> EntryView {
    EntryView {
        seq: e.seq,
        at_ms: e.at_ms,
        actor: e.actor,
        action: e.action,
        target: e.target,
        detail: e.detail,
    }
}

#[derive(Serialize, ToSchema)]
struct EntryList {
    items: Vec<EntryView>,
    /// Pass this as `after` for the next page; absent when this was the last.
    next: Option<i64>,
}

#[derive(Serialize, ToSchema)]
struct Verified {
    /// True when every entry follows the one before and says what its hash says.
    intact: bool,
    /// The first entry that does not, when not intact.
    broken_at: Option<i64>,
}

fn admin(m: &Member) -> Result<()> {
    if m.standing.may_audit() {
        Ok(())
    } else {
        // Whoever may not read it is told what anyone is told about a thing they may not see.
        Err(Error::NotFound)
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/audit", operation_id = "audit_list", tag = "governance", params(WorkspacePath, Page),
    summary = "The workspace's audit trail, oldest first. Admins only.",
    responses(
        (status = 200, description = "A page of entries.", body = EntryList),
        (status = 400, description = "The page is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person administers.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn list(
    State(app): State<Shared>,
    m: Member,
    Query(page): Query<Page>,
) -> Result<Json<EntryList>> {
    admin(&m)?;
    let limit = page.limit.unwrap_or(DEFAULT_PAGE);
    if page.after < 0 || !(1..=MAX_PAGE).contains(&limit) {
        return Err(Error::Invalid(format!(
            "after is 0 or more and limit is 1 to {MAX_PAGE}"
        )));
    }
    let entries = app.audit.list(&m.ws, page.after, limit).await?;
    let next = i64::try_from(entries.len())
        .ok()
        .filter(|n| *n == limit)
        .and(entries.last().map(|e| e.seq));
    Ok(Json(EntryList {
        items: entries.into_iter().map(view).collect(),
        next,
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/audit/verify", operation_id = "audit_verify", tag = "governance", params(WorkspacePath),
    summary = "Checks the whole chain: no entry altered, removed or inserted. Admins only.",
    responses(
        (status = 200, description = "Whether the chain is whole.", body = Verified),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person administers.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn verify(State(app): State<Shared>, m: Member) -> Result<Json<Verified>> {
    admin(&m)?;
    let broken_at = app.audit.verify(&m.ws).await?;
    Ok(Json(Verified {
        intact: broken_at.is_none(),
        broken_at,
    }))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/audit", list)
        .get("/api/v1/workspaces/{ws}/audit/verify", verify)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(list, verify), components(schemas(Problem)))]
pub struct Doc;
