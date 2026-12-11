//! Who the caller is, and — on a server that runs without Loamz Data — its own workspaces and their members. With Data, workspaces and
//! members are Data's, and the routes here that would change them answer "not found".

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::{Directory, Membered, Space};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    auth::Caller,
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    member::Standing,
    platform::Workspaces,
    state::Shared,
};

const MAX_NAME: usize = 80;
const MAX_SUBJECT: usize = 128;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct SpacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct SpaceMemberPath {
    ws: String,
    /// The person's subject, as their token says it (`GET /me`).
    subject: String,
}

#[derive(Serialize, ToSchema)]
struct Me {
    /// Who the caller is: what a member is added by.
    subject: String,
    name: String,
    /// Whether the server has its own workspaces (no Loamz Data).
    standalone: bool,
    /// Whether the caller may create workspaces here.
    may_create_workspaces: bool,
}

#[derive(Serialize, ToSchema)]
struct SpaceView {
    id: String,
    name: String,
    /// `admin`, `member` or `viewer`.
    role: String,
    created_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct SpaceList {
    items: Vec<SpaceView>,
}

#[derive(Deserialize, ToSchema)]
struct NewSpace {
    name: String,
}

#[derive(Serialize, ToSchema)]
struct MemberView {
    subject: String,
    role: String,
    added_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct MemberList {
    items: Vec<MemberView>,
}

#[derive(Deserialize, ToSchema)]
struct MemberRole {
    /// `admin`, `member` or `viewer`.
    role: String,
}

fn view(space: Space, role: String) -> SpaceView {
    SpaceView {
        id: space.id,
        name: space.name,
        role,
        created_ms: space.created_ms,
    }
}

fn local(app: &Shared) -> Result<&Workspaces> {
    app.platform.own_workspaces().ok_or(Error::NotFound)
}

fn installation_admin(local: &Workspaces, caller: &Caller) -> bool {
    local.admins.contains(&caller.subject)
}

/// May change who is in the workspace: its admins, and the installation's (who can give a workspace back an admin).
async fn manages<'a>(local: &'a Workspaces, caller: &Caller, ws: &str) -> Result<&'a Directory> {
    let role = local.directory.role(ws, &caller.subject).await?;
    let admin = role.as_deref().and_then(Standing::parse) == Some(Standing::Admin);
    if admin || installation_admin(local, caller) {
        Ok(&local.directory)
    } else {
        Err(Error::NotFound)
    }
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

fn changed(outcome: &Membered) -> Result<StatusCode> {
    match outcome {
        Membered::Done => Ok(StatusCode::NO_CONTENT),
        Membered::Missing => Err(Error::NotFound),
        Membered::LastAdmin => Err(Error::Conflict(
            "a workspace keeps at least one admin".into(),
        )),
    }
}

#[utoipa::path(
    get, path = "/api/v1/me", operation_id = "me_get", tag = "workspaces",
    summary = "Who the caller is.",
    responses((status = 200, description = "The caller.", body = Me), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"))
)]
async fn me(State(app): State<Shared>, caller: Caller) -> Json<Me> {
    let own = app.platform.own_workspaces();
    Json(Me {
        standalone: own.is_some(),
        may_create_workspaces: own.is_some_and(|w| installation_admin(w, &caller)),
        subject: caller.subject,
        name: caller.name,
    })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces", operation_id = "workspaces_list", tag = "workspaces",
    summary = "The caller's workspaces (a server without Loamz Data).",
    responses((status = 200, description = "The workspaces.", body = SpaceList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "This server's workspaces are Loamz Data's.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, caller: Caller) -> Result<Json<SpaceList>> {
    let items = local(&app)?
        .directory
        .of(&caller.subject)
        .await?
        .into_iter()
        .map(|(s, role)| view(s, role))
        .collect();
    Ok(Json(SpaceList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces", operation_id = "workspaces_create", tag = "workspaces", request_body = NewSpace,
    summary = "Create a workspace; the caller is its admin. Only the installation's admins.",
    responses(
        (status = 201, description = "The workspace.", body = SpaceView),
        (status = 400, description = "The name is not valid, or the caller may not create workspaces.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "This server's workspaces are Loamz Data's.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The name is taken.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    caller: Caller,
    body: Bytes,
) -> Result<(StatusCode, Json<SpaceView>)> {
    let local = local(&app)?;
    if !installation_admin(local, &caller) {
        return Err(Error::Invalid(
            "only an admin of this installation creates workspaces".into(),
        ));
    }
    let req: NewSpace = parse(&body)?;
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(Error::Invalid(format!(
            "a name is 1 to {MAX_NAME} characters"
        )));
    }
    let space = local
        .directory
        .create(name, &caller.subject)
        .await?
        .ok_or_else(|| Error::Conflict(format!("a workspace named {name} exists")))?;
    Ok((StatusCode::CREATED, Json(view(space, "admin".into()))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}", operation_id = "workspaces_get", tag = "workspaces", params(SpacePath),
    summary = "One workspace and the caller's role in it (a server without Loamz Data).",
    responses((status = 200, description = "The workspace.", body = SpaceView), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The caller is not in it.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    caller: Caller,
    Path(ws): Path<String>,
) -> Result<Json<SpaceView>> {
    let directory = &local(&app)?.directory;
    let role = directory
        .role(&ws, &caller.subject)
        .await?
        .ok_or(Error::NotFound)?;
    let space = directory.get(&ws).await?.ok_or(Error::NotFound)?;
    Ok(Json(view(space, role)))
}

#[derive(Serialize, ToSchema)]
struct StandingView {
    /// `admin`, `member` or `viewer`.
    role: &'static str,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/standing", operation_id = "workspaces_standing", tag = "workspaces", params(SpacePath),
    summary = "What the caller is in the workspace, with or without Loamz Data.",
    responses((status = 200, description = "The caller's role.", body = StandingView), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The caller is not in it.", body = Problem, content_type = "application/problem+json"))
)]
async fn standing(m: Member) -> Json<StandingView> {
    Json(StandingView {
        role: m.standing.name(),
    })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/members", operation_id = "members_list", tag = "workspaces", params(SpacePath),
    summary = "Who is in the workspace. Admins.",
    responses((status = 200, description = "The members.", body = MemberList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "Not the caller's to see.", body = Problem, content_type = "application/problem+json"))
)]
async fn members(
    State(app): State<Shared>,
    caller: Caller,
    Path(ws): Path<String>,
) -> Result<Json<MemberList>> {
    let directory = manages(local(&app)?, &caller, &ws).await?;
    let items = directory
        .members(&ws)
        .await?
        .into_iter()
        .map(|m| MemberView {
            subject: m.subject,
            role: m.role,
            added_ms: m.added_ms,
        })
        .collect();
    Ok(Json(MemberList { items }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/members/{subject}", operation_id = "members_set", tag = "workspaces", params(SpaceMemberPath), request_body = MemberRole,
    summary = "Add a person or change their role. Admins.",
    responses(
        (status = 204, description = "Done."),
        (status = 400, description = "The role or subject is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Not the caller's to change.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It would leave no admin.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn set_member(
    State(app): State<Shared>,
    caller: Caller,
    Path((ws, subject)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let directory = manages(local(&app)?, &caller, &ws).await?;
    let req: MemberRole = parse(&body)?;
    if Standing::parse(&req.role).is_none() {
        return Err(Error::Invalid("a role is admin, member or viewer".into()));
    }
    if subject.is_empty() || subject.len() > MAX_SUBJECT || subject == loamz_agents_stores::ERASED {
        return Err(Error::Invalid("name a person's subject".into()));
    }
    changed(
        &directory
            .set(&ws, &subject, &req.role, &caller.subject)
            .await?,
    )
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/members/{subject}", operation_id = "members_remove", tag = "workspaces", params(SpaceMemberPath),
    summary = "Take a person out of the workspace. Admins.",
    responses(
        (status = 204, description = "Done."),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Not the caller's to change, or not a member.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It would leave no admin.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn remove_member(
    State(app): State<Shared>,
    caller: Caller,
    Path((ws, subject)): Path<(String, String)>,
) -> Result<StatusCode> {
    let directory = manages(local(&app)?, &caller, &ws).await?;
    changed(&directory.remove(&ws, &subject, &caller.subject).await?)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/me", me)
        .get("/api/v1/workspaces", list)
        .post("/api/v1/workspaces", create)
        .get("/api/v1/workspaces/{ws}", get)
        .get("/api/v1/workspaces/{ws}/standing", standing)
        .get("/api/v1/workspaces/{ws}/members", members)
        .put("/api/v1/workspaces/{ws}/members/{subject}", set_member)
        .delete("/api/v1/workspaces/{ws}/members/{subject}", remove_member)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(me, list, create, get, standing, members, set_member, remove_member),
    components(schemas(Problem))
)]
pub struct Doc;
