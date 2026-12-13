//! Inviting people into a workspace by their email address. They join when they sign in with it.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::{Invitation, Invited};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    auth::{Caller, as_address},
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Standing,
    spaces::parse,
    state::Shared,
};

const MAX_EMAIL: usize = 254;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct InvitationPath {
    ws: String,
    email: String,
}

#[derive(Serialize, ToSchema)]
struct InvitationView {
    email: String,
    /// `admin`, `member` or `viewer`.
    role: String,
    invited_ms: i64,
}

impl From<Invitation> for InvitationView {
    fn from(invitation: Invitation) -> Self {
        Self {
            email: invitation.email,
            role: invitation.role,
            invited_ms: invitation.invited_ms,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct InvitationList {
    items: Vec<InvitationView>,
}

#[derive(Deserialize, ToSchema)]
struct NewInvitation {
    email: String,
    /// `admin`, `member` or `viewer`.
    role: String,
}

/// The address in the form it is kept and compared in; `None` when it is none.
fn address(text: &str) -> Option<String> {
    let email = as_address(text);
    let (name, host) = email.split_once('@')?;
    let has_odd = email.contains(|c: char| c.is_whitespace() || c.is_control());
    let is_whole = !name.is_empty() && !host.is_empty() && !host.contains('@');
    (is_whole && !has_odd && email.len() <= MAX_EMAIL).then_some(email)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/invitations", operation_id = "invitations_list", tag = "workspaces", params(WorkspacePath),
    summary = "Who was invited and has not signed in yet. Admins.",
    responses((status = 200, description = "The invitations.", body = InvitationList), Unauthorized, (status = 404, description = "Not the caller's to see.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(
    State(app): State<Shared>,
    caller: Caller,
    Path(ws): Path<String>,
) -> Result<Json<InvitationList>> {
    app.workspaces.managed_by(&caller, &ws).await?;
    let invitations = app.workspaces.people.invitations(&ws).await?;
    let items = invitations.into_iter().map(InvitationView::from).collect();
    Ok(Json(InvitationList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/invitations", operation_id = "invitations_create", tag = "workspaces", params(WorkspacePath), request_body = NewInvitation,
    summary = "Invite a person by email address. Admins.",
    description = "They become a member when they sign in with that address and the sign-in provider has verified it. Inviting again changes the role. No email is sent.",
    responses(
        (status = 204, description = "Invited."),
        (status = 400, description = "The address or role is not valid.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "Not the caller's to change.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "A member has that address.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    caller: Caller,
    Path(ws): Path<String>,
    body: Bytes,
) -> Result<StatusCode> {
    app.workspaces.managed_by(&caller, &ws).await?;
    let req: NewInvitation = parse(&body)?;
    let email =
        address(&req.email).ok_or_else(|| Error::Invalid("that is not an email address".into()))?;
    if Standing::parse(&req.role).is_none() {
        return Err(Error::Invalid("a role is admin, member or viewer".into()));
    }
    let people = &app.workspaces.people;
    match people
        .invite(&ws, &email, &req.role, &caller.subject)
        .await?
    {
        Invited::Done => Ok(StatusCode::NO_CONTENT),
        Invited::Missing => Err(Error::NotFound),
        Invited::MemberAlready => Err(Error::Conflict(format!("{email} is a member already"))),
    }
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/invitations/{email}", operation_id = "invitations_withdraw", tag = "workspaces", params(InvitationPath),
    summary = "Take an invitation back. Admins.",
    responses((status = 204, description = "Done."), Unauthorized, (status = 404, description = "Not the caller's to change, or not invited.", body = Problem, content_type = "application/problem+json"))
)]
async fn withdraw(
    State(app): State<Shared>,
    caller: Caller,
    Path((ws, email)): Path<(String, String)>,
) -> Result<StatusCode> {
    app.workspaces.managed_by(&caller, &ws).await?;
    let people = &app.workspaces.people;
    let email = as_address(&email);
    if people.withdraw(&ws, &email, &caller.subject).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/invitations", list)
        .post("/api/v1/workspaces/{ws}/invitations", create)
        .delete("/api/v1/workspaces/{ws}/invitations/{email}", withdraw)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(list, create, withdraw), components(schemas(Problem)))]
pub struct Doc;

#[cfg(test)]
mod tests {
    use super::address;

    #[test]
    fn an_address_is_kept_in_small_letters_and_anything_else_is_refused() {
        assert_eq!(
            address("  Bob@Example.COM ").as_deref(),
            Some("bob@example.com")
        );
        for bad in [
            "",
            "bob",
            "@example.com",
            "bob@",
            "a@b@c",
            "bob smith@example.com",
        ] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }
}
