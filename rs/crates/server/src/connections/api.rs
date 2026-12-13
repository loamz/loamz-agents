//! The HTTP side of connections: reads requests, builds responses.

use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
};
use loamz_agents_integration::ActingAs;
use serde::Deserialize;
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{
    LinkedConnection,
    service::{self, Draft},
    views::{
        ConnectionList, ConnectionPartList, ConnectionToolList, ConnectionView, KindList,
        connection_view,
    },
};
use crate::{
    auth::Caller,
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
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
struct ConnectionPath {
    ws: String,
    /// The connection's id.
    id: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewConnection {
    kind: String,
    /// Letters, digits, dashes and underscores. Left out for a kind that a workspace has one of.
    name: Option<String>,
    address: String,
    /// Kept in the vault. Nothing ever shows it again.
    #[schema(write_only)]
    secret: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ConnectionSecret {
    /// Replaces the secret it has. An empty one takes it away.
    #[schema(write_only)]
    secret: String,
}

/// The request itself is never repeated in the answer: there may be a secret in it.
fn body<T>(request: std::result::Result<Json<T>, JsonRejection>) -> Result<T> {
    request
        .map(|Json(body)| body)
        .map_err(|_| Error::Invalid("the request body is not valid".into()))
}

async fn found(app: &Shared, member: &Member, id: &str) -> Result<LinkedConnection> {
    let connection = app.connections.find(&member.ws, id).await?;
    connection.ok_or(Error::NotFound)
}

#[utoipa::path(
    get, path = "/api/v1/connection-kinds", operation_id = "connection_kinds_list", tag = "connections",
    summary = "The kinds of systems that workspaces can be connected to here.",
    responses((status = 200, description = "The kinds.", body = KindList), Unauthorized)
)]
async fn kinds(State(app): State<Shared>, _: Caller) -> Json<KindList> {
    let kinds = app.connections.kinds().iter();
    let items = kinds.map(|kind| kind.as_ref().into()).collect();
    Json(KindList { items })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/connections", operation_id = "connections_list", tag = "connections", params(WorkspacePath),
    summary = "The workspace's connections.",
    responses(
        (status = 200, description = "The connections, by name.", body = ConnectionList),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn list(State(app): State<Shared>, member: Member) -> Result<Json<ConnectionList>> {
    let connections = app.connections.store.list(&member.ws).await?;
    let items = connections
        .into_iter()
        .map(|connection| connection_view(&app, &member, connection))
        .collect();
    Ok(Json(ConnectionList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/connections", operation_id = "connections_create", tag = "connections", params(WorkspacePath), request_body = NewConnection,
    summary = "Connect the workspace to a system. Members; some kinds only admins.",
    responses(
        (status = 201, description = "The connection.", body = ConnectionView),
        (status = 400, description = "The system does not take the address or the secret, or the caller may not add this kind.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person may change.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The name is taken, or the workspace is connected to this system already.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The system or the vault is not reachable.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    member: Member,
    request: std::result::Result<Json<NewConnection>, JsonRejection>,
) -> Result<(StatusCode, Json<ConnectionView>)> {
    let new = body(request)?;
    let draft = Draft {
        kind: &new.kind,
        name: new.name.as_deref(),
        address: &new.address,
        secret: new.secret.as_deref(),
    };
    let connection = service::add(&app, &member, &draft).await?;
    Ok((
        StatusCode::CREATED,
        Json(connection_view(&app, &member, connection)),
    ))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/connections/{id}", operation_id = "connections_get", tag = "connections", params(ConnectionPath),
    summary = "One connection.",
    responses(
        (status = 200, description = "The connection.", body = ConnectionView),
        Unauthorized,
        (status = 404, description = "There is no such connection.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn get(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<ConnectionView>> {
    let connection = app.connections.store.get(&member.ws, &id).await?;
    let connection = connection.ok_or(Error::NotFound)?;
    Ok(Json(connection_view(&app, &member, connection)))
}

#[utoipa::path(
    patch, path = "/api/v1/workspaces/{ws}/connections/{id}", operation_id = "connections_set_secret", tag = "connections", params(ConnectionPath), request_body = ConnectionSecret,
    summary = "Give a connection another secret, or take it away. Whoever added it, or an admin.",
    responses(
        (status = 204, description = "Done."),
        (status = 400, description = "The system does not take the secret.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "There is no such connection, or it is not the caller's to change.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The system or the vault is not reachable.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn set_secret(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
    request: std::result::Result<Json<ConnectionSecret>, JsonRejection>,
) -> Result<StatusCode> {
    let secret = body(request)?.secret;
    let secret = Some(secret.as_str()).filter(|secret| !secret.is_empty());
    service::change_secret(&app, &member, &id, secret).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/connections/{id}", operation_id = "connections_delete", tag = "connections", params(ConnectionPath),
    summary = "Remove a connection and destroy its secret. Whoever added it, or an admin.",
    responses(
        (status = 204, description = "Removed."),
        Unauthorized,
        (status = 404, description = "There is no such connection, or it is not the caller's to change.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The connection is gone, but its secret could not be destroyed yet: ask again.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    service::remove(&app, &member, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/connections/{id}/tools", operation_id = "connections_tools", tag = "connections", params(ConnectionPath),
    summary = "The tools a connection offers now.",
    responses(
        (status = 200, description = "The tools.", body = ConnectionToolList),
        Unauthorized,
        (status = 404, description = "There is no such connection.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The system does not answer.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn tools(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<ConnectionToolList>> {
    let LinkedConnection { kind, link } = found(&app, &member, &id).await?;
    let offered = kind.offers(link.as_ref()).await?;
    let items = offered.into_iter().map(Into::into).collect();
    Ok(Json(ConnectionToolList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/connections/{id}/parts", operation_id = "connections_parts", tag = "connections", params(ConnectionPath),
    summary = "The parts of a connection that the caller can see and may give to an agent, such as the catalogs of Loamz Data.",
    responses(
        (status = 200, description = "The parts; none for a kind that has none.", body = ConnectionPartList),
        Unauthorized,
        (status = 404, description = "There is no such connection.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The system does not answer.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn parts(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<ConnectionPartList>> {
    let LinkedConnection { kind, link } = found(&app, &member, &id).await?;
    let seen_by = ActingAs::from(&member.caller);
    let parts = kind.parts(link.as_ref(), &seen_by).await?;
    let items = parts.into_iter().map(Into::into).collect();
    Ok(Json(ConnectionPartList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/connections/{id}/test", operation_id = "connections_test", tag = "connections", params(ConnectionPath),
    summary = "Whether a connection works now.",
    responses(
        (status = 204, description = "It does."),
        (status = 400, description = "The system does not take the address or the secret any more.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "There is no such connection.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The system does not answer.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn test(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    let connection = found(&app, &member, &id).await?;
    service::test(&member, &connection).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    let all = "/api/v1/workspaces/{ws}/connections";
    let one = format!("{all}/{{id}}");
    Routes::new()
        .get("/api/v1/connection-kinds", kinds)
        .get(all, list)
        .post(all, create)
        .get(&one, get)
        .patch(&one, set_secret)
        .delete(&one, delete)
        .get(&format!("{one}/tools"), tools)
        .get(&format!("{one}/parts"), parts)
        .post(&format!("{one}/test"), test)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(kinds, list, create, get, set_secret, delete, tools, parts, test),
    components(schemas(Problem))
)]
pub struct Doc;
