//! The HTTP side of MCP connections: reads requests, builds responses.

//! MCP connections and the write-only credentials held for them in `OpenBao`.

use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
};
use loamz_agents_mcp::{Tool as RemoteTool, tool_name};
use loamz_agents_stores::{Connection, Connections, NewConnection as SavedConnection, Saved};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    member::Standing,
    state::Shared,
};

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
struct ConnectionPath {
    ws: String,
    id: String,
}

#[derive(Serialize, ToSchema)]
struct McpConnection {
    id: String,
    name: String,
    owner: String,
    created_ms: i64,
}

impl From<Connection> for McpConnection {
    fn from(c: Connection) -> Self {
        Self {
            id: c.id,
            name: c.name,
            owner: c.owner,
            created_ms: c.created_ms,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewMcpConnection {
    name: String,
    url: String,
    #[schema(write_only)]
    credential: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct McpTool {
    name: String,
    description: String,
    input_schema: Map<String, Value>,
}

impl From<RemoteTool> for McpTool {
    fn from(tool: RemoteTool) -> Self {
        Self {
            name: tool.name,
            description: tool.description,
            input_schema: tool.input_schema,
        }
    }
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/connections", operation_id = "connections_list", tag = "mcp", params(WorkspacePath),
    responses((status = 200, description = "Workspace connections.", body = [McpConnection]), (status = 401, description = "Sign in required.", body = Problem), (status = 404, description = "Workspace not found.", body = Problem)))]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<Vec<McpConnection>>> {
    Ok(Json(
        app.mcp
            .connections
            .list(&m.ws)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/connections", operation_id = "connections_create", tag = "mcp", params(WorkspacePath), request_body = NewMcpConnection,
    responses((status = 201, description = "Connection created.", body = McpConnection), (status = 400, description = "Invalid connection.", body = Problem), (status = 409, description = "Name in use.", body = Problem), (status = 503, description = "Vault unavailable.", body = Problem)))]
async fn create(
    State(app): State<Shared>,
    m: Member,
    req: std::result::Result<Json<NewMcpConnection>, JsonRejection>,
) -> Result<(StatusCode, Json<McpConnection>)> {
    if !m.standing.may_build() {
        return Err(Error::NotFound);
    }
    let Json(req) = req.map_err(|_| Error::Invalid("invalid connection".into()))?;
    if !tool_name(&req.name) {
        return Err(Error::Invalid(
            "use letters, numbers, dash or underscore in a connection name".into(),
        ));
    }
    if req.url.len() > 2048
        || req.credential.as_ref().is_some_and(|token| {
            token.len() < 8
                || token.len() > 4096
                || !token.bytes().all(|b| b.is_ascii_graphic())
                || req.url.contains(token)
                || req.name.contains(token)
        })
    {
        return Err(Error::Invalid("invalid connection".into()));
    }
    let url = app.mcp.endpoints.parse(&req.url).map_err(|_| {
        Error::Invalid("use an approved HTTPS MCP address without credentials or a query".into())
    })?;
    let id = Connections::new_id();
    let mut secret_ref = String::new();
    if let Some(token) = req.credential {
        secret_ref = format!("loamz-agents/mcp/{id}#token");
        app.mcp.vault()?.write(&secret_ref, &token).await?;
    }
    let c = SavedConnection {
        id: &id,
        name: &req.name,
        url: url.as_str(),
        secret_ref: &secret_ref,
    };
    match app
        .mcp
        .connections
        .create(&m.ws, &m.caller.subject, &c)
        .await?
    {
        Saved::Done(connection) => Ok((StatusCode::CREATED, Json(connection.into()))),
        Saved::NameTaken => {
            if !secret_ref.is_empty() {
                app.mcp.vault()?.destroy(&secret_ref).await?;
            }
            Err(Error::Conflict("a connection with that name exists".into()))
        }
    }
}

#[utoipa::path(delete, path = "/api/v1/workspaces/{ws}/connections/{id}", operation_id = "connections_delete", tag = "mcp", params(ConnectionPath),
    responses((status = 204, description = "Connection deleted."), (status = 404, description = "Connection not found.", body = Problem)))]
async fn delete(
    State(app): State<Shared>,
    m: Member,
    Path(p): Path<ConnectionPath>,
) -> Result<StatusCode> {
    if p.ws != m.ws {
        return Err(Error::NotFound);
    }
    let admin = m.standing == Standing::Admin;
    let reference = app
        .mcp
        .connections
        .delete(&m.ws, &m.caller.subject, admin, &p.id)
        .await?
        .ok_or(Error::NotFound)?;
    if !reference.is_empty() {
        app.mcp.vault()?.destroy(&reference).await?;
        app.mcp.connections.finish_delete(&m.ws, &p.id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn found(app: &Shared, m: &Member, path: &ConnectionPath) -> Result<Connection> {
    if path.ws != m.ws {
        return Err(Error::NotFound);
    }
    app.mcp
        .connections
        .get(&m.ws, &path.id)
        .await?
        .ok_or(Error::NotFound)
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/connections/{id}/tools", operation_id = "connections_tools", tag = "mcp", params(ConnectionPath),
    responses((status = 200, description = "Tools currently offered.", body = [McpTool]), (status = 404, description = "Connection not found.", body = Problem), (status = 503, description = "MCP server unavailable.", body = Problem)))]
async fn tools(
    State(app): State<Shared>,
    m: Member,
    Path(p): Path<ConnectionPath>,
) -> Result<Json<Vec<McpTool>>> {
    let c = found(&app, &m, &p).await?;
    Ok(Json(
        app.mcp
            .discover(&c)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/connections/{id}/test", operation_id = "connections_test", tag = "mcp", params(ConnectionPath),
    responses((status = 204, description = "Connection answers."), (status = 404, description = "Connection not found.", body = Problem), (status = 503, description = "MCP server unavailable.", body = Problem)))]
async fn test(
    State(app): State<Shared>,
    m: Member,
    Path(p): Path<ConnectionPath>,
) -> Result<StatusCode> {
    let c = found(&app, &m, &p).await?;
    app.mcp.discover(&c).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    let base = "/api/v1/workspaces/{ws}/connections";
    let one = format!("{base}/{{id}}");
    Routes::new()
        .get(base, list)
        .post(base, create)
        .delete(&one, delete)
        .get(&format!("{one}/tools"), tools)
        .post(&format!("{one}/test"), test)
}

#[derive(OpenApi)]
#[openapi(paths(list, create, delete, tools, test), components(schemas(Problem)))]
pub struct Doc;
