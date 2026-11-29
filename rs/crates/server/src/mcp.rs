//! MCP connections and the write-only credentials held for them in `OpenBao`.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
};
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use loamz_agents_mcp::{Endpoints, Tool as RemoteTool, remote_tool_name, tool_name};
use loamz_agents_stores::{Connection, Connections, NewConnection as SavedConnection, Saved};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    member::Standing,
    state::Shared,
};

#[async_trait]
pub trait SecretStore: Send + Sync {
    async fn write(&self, reference: &str, credential: &str) -> Result<()>;
    async fn get(&self, reference: &str) -> Result<String>;
    async fn destroy(&self, reference: &str) -> Result<()>;
}

enum Login {
    Token(String),
    Role { id: String, secret: String },
}

struct OpenBao {
    http: reqwest::Client,
    address: String,
    mount: String,
    login: Login,
    session: Mutex<Option<(String, Instant)>>,
}

fn vault_unavailable() -> Error {
    Error::Unavailable("the connection vault is not available".into())
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

fn login_file(name: &str) -> std::result::Result<String, String> {
    let value =
        std::fs::read_to_string(name).map_err(|_| "could not read the OpenBao login file")?;
    if value.trim().is_empty() {
        return Err("the OpenBao login file is empty".into());
    }
    Ok(value.trim().into())
}

impl OpenBao {
    fn configured() -> std::result::Result<Option<Arc<dyn SecretStore>>, String> {
        let Some(address) = setting("LOAMZ_AGENTS_OPENBAO_ADDR") else {
            return Ok(None);
        };
        let address = reqwest::Url::parse(&address).map_err(|_| "invalid OpenBao address")?;
        let local = address
            .host_str()
            .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"));
        if !(address.scheme() == "https" || (address.scheme() == "http" && local))
            || !address.username().is_empty()
            || address.password().is_some()
            || address.query().is_some()
            || address.fragment().is_some()
        {
            return Err("OpenBao must use HTTPS except on loopback".into());
        }
        let login = if let Some(file) = setting("LOAMZ_AGENTS_OPENBAO_TOKEN_FILE") {
            Login::Token(login_file(&file)?)
        } else {
            Login::Role {
                id: setting("LOAMZ_AGENTS_OPENBAO_ROLE_ID")
                    .ok_or("OpenBao needs a token file or an AppRole")?,
                secret: login_file(
                    &setting("LOAMZ_AGENTS_OPENBAO_SECRET_ID_FILE")
                        .ok_or("OpenBao AppRole needs a secret ID file")?,
                )?,
            }
        };
        let mount = setting("LOAMZ_AGENTS_OPENBAO_MOUNT").unwrap_or_else(|| "secret".into());
        if !tool_name(&mount) {
            return Err("invalid OpenBao mount name".into());
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "could not initialize the OpenBao client")?;
        Ok(Some(Arc::new(Self {
            http,
            address: address.as_str().trim_end_matches('/').into(),
            mount,
            login,
            session: Mutex::new(None),
        })))
    }

    async fn token(&self) -> Result<reqwest::header::HeaderValue> {
        let token = match &self.login {
            Login::Token(token) => token.clone(),
            Login::Role { id, secret } => {
                let mut session = self.session.lock().await;
                if let Some((token, expires)) = &*session
                    && Instant::now() < *expires
                {
                    token.clone()
                } else {
                    let response = self
                        .http
                        .post(format!("{}/v1/auth/approle/login", self.address))
                        .json(&json!({"role_id": id, "secret_id": secret}))
                        .send()
                        .await
                        .map_err(|_| vault_unavailable())?;
                    if !response.status().is_success() {
                        return Err(vault_unavailable());
                    }
                    let body: Value = response.json().await.map_err(|_| vault_unavailable())?;
                    let token = body["auth"]["client_token"]
                        .as_str()
                        .ok_or_else(vault_unavailable)?
                        .to_owned();
                    let seconds = body["auth"]["lease_duration"]
                        .as_u64()
                        .unwrap_or(0)
                        .clamp(0, 3600);
                    *session = Some((
                        token.clone(),
                        Instant::now() + Duration::from_secs(seconds.saturating_sub(10)),
                    ));
                    token
                }
            }
        };
        let mut header =
            reqwest::header::HeaderValue::from_str(&token).map_err(|_| vault_unavailable())?;
        header.set_sensitive(true);
        Ok(header)
    }

    fn path(&self, reference: &str, kind: &str) -> Result<String> {
        // What this server keeps: an MCP connection's credential, and a workspace's workflow identity.
        let (area, id) = ["mcp", "workflow"]
            .iter()
            .find_map(|area| {
                reference
                    .strip_prefix(&format!("loamz-agents/{area}/"))
                    .and_then(|s| s.strip_suffix("#token"))
                    .filter(|s| tool_name(s))
                    .map(|id| (*area, id))
            })
            .ok_or_else(vault_unavailable)?;
        Ok(format!(
            "{}/v1/{}/{kind}/loamz-agents/{area}/{id}",
            self.address, self.mount
        ))
    }
}

#[async_trait]
impl SecretStore for OpenBao {
    async fn write(&self, reference: &str, credential: &str) -> Result<()> {
        let response = self
            .http
            .post(self.path(reference, "data")?)
            .header("X-Vault-Token", self.token().await?)
            .json(&json!({"options":{"cas":0},"data":{"token":credential}}))
            .send()
            .await
            .map_err(|_| vault_unavailable())?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(vault_unavailable())
        }
    }

    async fn get(&self, reference: &str) -> Result<String> {
        let response = self
            .http
            .get(self.path(reference, "data")?)
            .header("X-Vault-Token", self.token().await?)
            .send()
            .await
            .map_err(|_| vault_unavailable())?;
        if !response.status().is_success() {
            return Err(vault_unavailable());
        }
        let body: Value = response.json().await.map_err(|_| vault_unavailable())?;
        body["data"]["data"]["token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or_else(vault_unavailable)
    }

    async fn destroy(&self, reference: &str) -> Result<()> {
        let response = self
            .http
            .delete(self.path(reference, "metadata")?)
            .header("X-Vault-Token", self.token().await?)
            .send()
            .await
            .map_err(|_| vault_unavailable())?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(vault_unavailable())
        }
    }
}

pub struct Mcp {
    pub connections: Connections,
    endpoints: Endpoints,
    secrets: Option<Arc<dyn SecretStore>>,
}

impl Mcp {
    pub fn configured(connections: Connections) -> std::result::Result<Self, String> {
        let hosts = setting("LOAMZ_AGENTS_MCP_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(str::to_owned)
            .collect();
        Ok(Self::new(connections, hosts, OpenBao::configured()?))
    }

    #[must_use]
    pub fn new(
        connections: Connections,
        hosts: Vec<String>,
        secrets: Option<Arc<dyn SecretStore>>,
    ) -> Self {
        Self {
            connections,
            endpoints: Endpoints::new(hosts),
            secrets,
        }
    }

    #[must_use]
    pub fn with_endpoints(
        connections: Connections,
        endpoints: Endpoints,
        secrets: Option<Arc<dyn SecretStore>>,
    ) -> Self {
        Self {
            connections,
            endpoints,
            secrets,
        }
    }

    pub(crate) fn vault(&self) -> Result<&dyn SecretStore> {
        self.secrets.as_deref().ok_or_else(vault_unavailable)
    }

    async fn credential(&self, connection: &Connection) -> Result<Option<String>> {
        if connection.secret_ref.is_empty() {
            return Ok(None);
        }
        Ok(Some(self.vault()?.get(&connection.secret_ref).await?))
    }

    async fn discover(&self, connection: &Connection) -> Result<Vec<RemoteTool>> {
        let credential = self.credential(connection).await?;
        self.endpoints
            .tools(&connection.url, credential.as_deref())
            .await
            .map_err(|_| Error::Unavailable("the MCP server is not available".into()))
    }

    pub(crate) async fn tool_exists(&self, workspace: &str, qualified: &str) -> Result<bool> {
        let Some((name, tool)) = qualified_name(qualified) else {
            return Ok(false);
        };
        let Some(connection) = self.connections.named(workspace, name).await? else {
            return Ok(false);
        };
        Ok(self
            .discover(&connection)
            .await?
            .iter()
            .any(|t| t.name == tool))
    }

    pub(crate) async fn tools(self: &Arc<Self>, workspace: &str) -> Result<Vec<(String, String)>> {
        let mut tools = Vec::new();
        for connection in self.connections.list(workspace).await? {
            // An unavailable connection has its own test route. Built-in tools remain listed.
            if let Ok(remote) = self.discover(&connection).await {
                tools.extend(
                    remote
                        .into_iter()
                        .map(|t| (format!("mcp.{}.{}", connection.name, t.name), t.description)),
                );
            }
        }
        Ok(tools)
    }

    pub(crate) async fn for_run(
        self: &Arc<Self>,
        workspace: &str,
        names: &[String],
    ) -> Result<Vec<Arc<dyn Tool>>> {
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for connection in self.connections.list(workspace).await? {
            if !names
                .iter()
                .any(|n| qualified_name(n).is_some_and(|(name, _)| name == connection.name))
            {
                continue;
            }
            for remote in self.discover(&connection).await? {
                let name = format!("mcp.{}.{}", connection.name, remote.name);
                if names.contains(&name) {
                    tools.push(Arc::new(RunTool {
                        mcp: self.clone(),
                        workspace: workspace.into(),
                        connection: connection.id.clone(),
                        name,
                        remote,
                    }));
                }
            }
        }
        Ok(tools)
    }
}

pub(crate) fn qualified_name(name: &str) -> Option<(&str, &str)> {
    let (connection, tool) = name.strip_prefix("mcp.")?.split_once('.')?;
    (tool_name(connection) && remote_tool_name(tool)).then_some((connection, tool))
}

struct RunTool {
    mcp: Arc<Mcp>,
    workspace: String,
    connection: String,
    name: String,
    remote: RemoteTool,
}

#[async_trait]
impl Tool for RunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.clone(),
            description: self.remote.description.clone(),
            parameters: Value::Object(self.remote.input_schema.clone()),
        }
    }

    async fn call(&self, args: Value) -> std::result::Result<String, ToolError> {
        let Value::Object(args) = args else {
            return Err(ToolError("tool arguments must be an object".into()));
        };
        let unavailable = || ToolError("the MCP tool is not available".into());
        let connection = self
            .mcp
            .connections
            .get(&self.workspace, &self.connection)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?;
        let credential = self
            .mcp
            .credential(&connection)
            .await
            .map_err(|_| unavailable())?;
        self.mcp
            .endpoints
            .call(
                &connection.url,
                credential.as_deref(),
                &self.remote.name,
                args,
            )
            .await
            .map_err(|error| ToolError(error.to_string()))
    }
}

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
