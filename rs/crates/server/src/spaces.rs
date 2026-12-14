//! Who the caller is, the workspaces of this server and who belongs to them.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_stores::{Directory, Membered, People, Space};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    auth::Caller,
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::{Member, Standing},
    state::Shared,
};

const MAX_NAME: usize = 80;
const MAX_SUBJECT: usize = 128;

/// The workspaces this server keeps.
pub struct Workspaces {
    pub directory: Directory,
    pub people: People,
    pub admins: Vec<String>, // The subjects of the installation's admins: they create workspaces
}

impl Workspaces {
    /// What a person is in a workspace; `None` when they do not belong to it.
    pub async fn standing(&self, workspace: &str, subject: &str) -> Result<Option<Standing>> {
        let role = self.directory.role(workspace, subject).await?;
        Ok(role.as_deref().and_then(Standing::parse))
    }

    fn is_run_by(&self, caller: &Caller) -> bool {
        self.admins.contains(&caller.subject)
    }

    /// The members of a workspace, for its admins and for the installation's, who can give a workspace back an admin.
    pub(crate) async fn managed_by(&self, caller: &Caller, workspace: &str) -> Result<&Directory> {
        let standing = self.standing(workspace, &caller.subject).await?;
        if standing == Some(Standing::Admin) || self.is_run_by(caller) {
            Ok(&self.directory)
        } else {
            Err(Error::NotFound)
        }
    }
}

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

/// Both together: only the workspaces that are connected to this system.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct ConnectedTo {
    /// The kind of the connection, such as `loamz-data`.
    connected_kind: Option<String>,
    /// Its address: for `loamz-data`, the id of a workspace there.
    connected_address: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct Me {
    /// Who the caller is: what a member is added by.
    subject: String,
    name: String,
    /// The address they can be invited by: only one their sign-in provider verified.
    email: Option<String>,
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
    /// What their sign-in last said; empty until they have signed in.
    name: String,
    /// Empty when their sign-in provider has verified none.
    email: String,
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

pub(crate) fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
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
    description = "Also lets them into the workspaces their address was invited to, so ask this before listing workspaces.",
    responses((status = 200, description = "The caller.", body = Me), Unauthorized)
)]
async fn me(State(app): State<Shared>, caller: Caller) -> Result<Json<Me>> {
    let people = &app.workspaces.people;
    people
        .signed_in(&caller.subject, &caller.name, &caller.email)
        .await?;
    Ok(Json(Me {
        may_create_workspaces: app.workspaces.is_run_by(&caller),
        subject: caller.subject,
        name: caller.name,
        email: Some(caller.email).filter(|email| !email.is_empty()),
    }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces", operation_id = "workspaces_list", tag = "workspaces", params(ConnectedTo),
    summary = "The caller's workspaces.",
    responses((status = 200, description = "The workspaces.", body = SpaceList), Unauthorized)
)]
async fn list(
    State(app): State<Shared>,
    caller: Caller,
    Query(only): Query<ConnectedTo>,
) -> Result<Json<SpaceList>> {
    let mut spaces = app.workspaces.directory.of(&caller.subject).await?;
    if let (Some(kind), Some(address)) = (&only.connected_kind, &only.connected_address) {
        let connections = &app.connections.store;
        let connected = connections.workspaces_connected_to(kind, address).await?;
        spaces.retain(|(space, _)| connected.contains(&space.id));
    }
    let items = spaces.into_iter().map(|(s, role)| view(s, role)).collect();
    Ok(Json(SpaceList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces", operation_id = "workspaces_create", tag = "workspaces", request_body = NewSpace,
    summary = "Create a workspace; the caller is its admin. Only the installation's admins.",
    responses(
        (status = 201, description = "The workspace.", body = SpaceView),
        (status = 400, description = "The name is not valid, or the caller may not create workspaces.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 409, description = "The name is taken.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    caller: Caller,
    body: Bytes,
) -> Result<(StatusCode, Json<SpaceView>)> {
    if !app.workspaces.is_run_by(&caller) {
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
    let space = app.workspaces.directory.create(name, &caller.subject);
    let space = space
        .await?
        .ok_or_else(|| Error::Conflict(format!("a workspace named {name} exists")))?;
    Ok((StatusCode::CREATED, Json(view(space, "admin".into()))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}", operation_id = "workspaces_get", tag = "workspaces", params(SpacePath),
    summary = "One workspace and the caller's role in it.",
    responses((status = 200, description = "The workspace.", body = SpaceView), Unauthorized, (status = 404, description = "The caller is not in it.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    caller: Caller,
    Path(ws): Path<String>,
) -> Result<Json<SpaceView>> {
    let directory = &app.workspaces.directory;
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
    summary = "What the caller is in the workspace.",
    responses((status = 200, description = "The caller's role.", body = StandingView), Unauthorized, (status = 404, description = "The caller is not in it.", body = Problem, content_type = "application/problem+json"))
)]
async fn standing(m: Member) -> Json<StandingView> {
    Json(StandingView {
        role: m.standing.name(),
    })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/members", operation_id = "members_list", tag = "workspaces", params(SpacePath),
    summary = "Who is in the workspace. Admins.",
    responses((status = 200, description = "The members.", body = MemberList), Unauthorized, (status = 404, description = "Not the caller's to see.", body = Problem, content_type = "application/problem+json"))
)]
async fn members(
    State(app): State<Shared>,
    caller: Caller,
    Path(ws): Path<String>,
) -> Result<Json<MemberList>> {
    let directory = app.workspaces.managed_by(&caller, &ws).await?;
    let items = directory
        .members(&ws)
        .await?
        .into_iter()
        .map(|m| MemberView {
            subject: m.subject,
            name: m.name,
            email: m.email,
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
        Unauthorized,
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
    let directory = app.workspaces.managed_by(&caller, &ws).await?;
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
        Unauthorized,
        (status = 404, description = "Not the caller's to change, or not a member.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It would leave no admin.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn remove_member(
    State(app): State<Shared>,
    caller: Caller,
    Path((ws, subject)): Path<(String, String)>,
) -> Result<StatusCode> {
    let directory = app.workspaces.managed_by(&caller, &ws).await?;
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
