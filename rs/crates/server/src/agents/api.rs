//! Agents: what a person in a workspace builds (instructions, tools, the catalogs it may read), saved as versions that never change,
//! one of them published for the rest of the workspace to talk to.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::{Agent, AgentVersion};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::service::{self, Draft};
use crate::{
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
struct AgentPath {
    ws: String,
    /// The agent's id.
    id: String,
}

/// An agent, as the list shows it.
#[derive(Serialize, ToSchema)]
struct AgentView {
    id: String,
    name: String,
    /// Whether the caller made it.
    mine: bool,
    /// The version the workspace talks to; 0 when none is published.
    published_version: i64,
    /// The newest version saved (only the owner sees what is newer than the published one).
    latest_version: i64,
    created_ms: i64,
    updated_ms: i64,
    /// The start of what the agent is told, for a list to show what it is for; empty when there is none.
    summary: String,
}

/// The first line of the instructions, cut short.
fn summary_of(instructions: &str) -> String {
    let line = instructions
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    if line.chars().count() > 140 {
        let mut cut: String = line.chars().take(139).collect();
        cut.push('…');
        cut
    } else {
        line.to_owned()
    }
}

fn view(a: &Agent, person: &str) -> AgentView {
    AgentView {
        id: a.id.clone(),
        name: a.name.clone(),
        mine: a.owner == person,
        published_version: a.published_version,
        latest_version: service::shown_version(a, person),
        created_ms: a.created_ms,
        updated_ms: a.updated_ms,
        summary: String::new(),
    }
}

#[derive(Serialize, ToSchema)]
struct AgentList {
    items: Vec<AgentView>,
}

/// One saved definition of an agent.
#[derive(Serialize, ToSchema)]
struct VersionView {
    version: i64,
    instructions: String,
    /// The tools it may use.
    tools: Vec<String>,
    /// The catalogs of Loamz Data it may read (ids). With none, it reads nothing.
    catalogs: Vec<String>,
    knowledge: Vec<String>,
    skills: Vec<String>,
    created_by: String,
    created_ms: i64,
}

fn version_view(v: AgentVersion) -> VersionView {
    VersionView {
        version: v.version,
        instructions: v.instructions,
        tools: v.tools,
        catalogs: v.catalogs,
        knowledge: v.knowledge,
        skills: v.skills.into_iter().map(|skill| skill.name).collect(),
        created_by: v.created_by,
        created_ms: v.created_ms,
    }
}

#[derive(Serialize, ToSchema)]
struct AgentDetail {
    #[serde(flatten)]
    agent: AgentView,
    /// The owner sees every version, newest first; anyone else only the published one.
    versions: Vec<VersionView>,
}

/// The definition of a version.
#[derive(Deserialize, ToSchema)]
#[schema(as = AgentDefinition)]
struct Definition {
    /// What the agent is for and how it behaves.
    instructions: String,
    /// The names of the tools it may use (see the tools list).
    #[serde(default)]
    tools: Vec<String>,
    /// The catalogs of Loamz Data it may read, by id.
    #[serde(default)]
    catalogs: Vec<String>,
    /// The workspace collections the agent may search.
    #[serde(default)]
    knowledge: Vec<String>,
    /// Published workspace or built-in skills, by name. Saving pins their versions.
    #[serde(default)]
    skills: Vec<String>,
}

impl Definition {
    fn draft(&self) -> Draft<'_> {
        Draft {
            instructions: &self.instructions,
            tools: &self.tools,
            catalogs: &self.catalogs,
            knowledge: &self.knowledge,
            skills: &self.skills,
        }
    }
}

#[derive(Deserialize, ToSchema)]
struct NewAgent {
    /// Unique in the workspace.
    name: String,
    #[serde(flatten)]
    definition: Definition,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PublishAgent)]
struct Publish {
    /// The version to publish, or 0 to take the agent back from the workspace.
    version: i64,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SavedAgentVersion)]
struct SavedVersion {
    version: i64,
}

/// A tool an agent may be given.
#[derive(Serialize, ToSchema)]
struct ToolView {
    name: String,
    description: String,
}

#[derive(Serialize, ToSchema)]
struct ToolList {
    items: Vec<ToolView>,
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

#[derive(Serialize, ToSchema)]
struct CatalogView {
    id: String,
    name: String,
}

#[derive(Serialize, ToSchema)]
struct CatalogList {
    items: Vec<CatalogView>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/catalogs", operation_id = "catalogs_list", tag = "agents", params(WorkspacePath),
    summary = "The catalogs of Loamz Data the caller can see, which an agent may be given. None on a server without Data.",
    responses((status = 200, description = "The catalogs.", body = CatalogList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "Loamz Data is not reachable.", body = Problem, content_type = "application/problem+json"))
)]
async fn catalogs(State(app): State<Shared>, m: Member) -> Result<Json<CatalogList>> {
    let items = app
        .platform
        .catalogs(&m.caller, &m.ws)
        .await?
        .into_iter()
        .map(|c| CatalogView {
            id: c.id,
            name: c.name,
        })
        .collect();
    Ok(Json(CatalogList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/tools", operation_id = "tools_list", tag = "agents", params(WorkspacePath),
    summary = "The tools an agent can be given.",
    responses((status = 200, description = "The tools.", body = ToolList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn tools(State(app): State<Shared>, m: Member) -> Result<Json<ToolList>> {
    let items = service::tools(&app, &m.ws)
        .await?
        .into_iter()
        .map(|(name, description)| ToolView { name, description })
        .collect();
    Ok(Json(ToolList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/agents", operation_id = "agents_list", tag = "agents", params(WorkspacePath),
    summary = "The agents of the workspace: the ones the caller made and the ones published to everyone.",
    responses((status = 200, description = "The agents, by name.", body = AgentList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<AgentList>> {
    let mut items = vec![];
    for (agent, instructions) in service::list(&app, &m).await? {
        let mut item = view(&agent, &m.caller.subject);
        item.summary = instructions.as_deref().map(summary_of).unwrap_or_default();
        items.push(item);
    }
    Ok(Json(AgentList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/agents", operation_id = "agents_create", tag = "agents", params(WorkspacePath), request_body = NewAgent,
    summary = "Make an agent. Its first version is saved but not published.",
    responses(
        (status = 201, description = "The agent.", body = AgentView),
        (status = 400, description = "The body is not valid, or the caller may only read in this workspace.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The name is taken in this workspace.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    m: Member,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<AgentView>)> {
    let req: NewAgent = parse(&body)?;
    let agent = service::create(&app, &m, &req.name, &req.definition.draft()).await?;
    Ok((StatusCode::CREATED, Json(view(&agent, &m.caller.subject))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/agents/{id}", operation_id = "agents_get", tag = "agents", params(AgentPath),
    summary = "An agent and its versions.",
    responses((status = 200, description = "The agent.", body = AgentDetail), Unauthorized, (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<AgentDetail>> {
    let (agent, versions) = service::get(&app, &m, &id).await?;
    Ok(Json(AgentDetail {
        agent: view(&agent, &m.caller.subject),
        versions: versions.into_iter().map(version_view).collect(),
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/agents/{id}", operation_id = "agents_save_version", tag = "agents", params(AgentPath), request_body = Definition,
    summary = "Save a new version of an agent. Only the person who made it can; nothing changes for the workspace until it is published.",
    responses(
        (status = 200, description = "The number of the new version.", body = SavedVersion),
        (status = 400, description = "The body is not valid, or the agent is not the caller's.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn save_version(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<Json<SavedVersion>> {
    let definition: Definition = parse(&body)?;
    let version = service::save_version(&app, &m, &id, &definition.draft()).await?;
    Ok(Json(SavedVersion { version }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/agents/{id}/publish", operation_id = "agents_publish", tag = "agents", params(AgentPath), request_body = Publish,
    summary = "Publish a version for the workspace to talk to, or with version 0 take the agent back. The agent's owner or a workspace admin.",
    responses(
        (status = 204, description = "Done."),
        (status = 400, description = "There is no such version, or the caller may not publish.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn publish(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<StatusCode> {
    let req: Publish = parse(&body)?;
    service::publish(&app, &m, &id, req.version).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/agents/{id}", operation_id = "agents_delete", tag = "agents", params(AgentPath),
    summary = "Delete an agent with its versions. The agent's owner or a workspace admin. Conversations that used it stay, with the plain assistant.",
    responses(
        (status = 204, description = "Deleted."),
        (status = 400, description = "The caller may not delete it.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    service::delete(&app, &m, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/tools", tools)
        .get("/api/v1/workspaces/{ws}/catalogs", catalogs)
        .get("/api/v1/workspaces/{ws}/agents", list)
        .post("/api/v1/workspaces/{ws}/agents", create)
        .get("/api/v1/workspaces/{ws}/agents/{id}", get)
        .put("/api/v1/workspaces/{ws}/agents/{id}", save_version)
        .post("/api/v1/workspaces/{ws}/agents/{id}/publish", publish)
        .delete("/api/v1/workspaces/{ws}/agents/{id}", delete)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(catalogs, tools, list, create, get, save_version, publish, delete),
    components(schemas(Problem))
)]
pub struct Doc;
