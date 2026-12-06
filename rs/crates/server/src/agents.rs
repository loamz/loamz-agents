//! Agents: what a person in a workspace builds (instructions, tools, the catalogs it may read), saved as versions that never change,
//! one of them published for the rest of the workspace to talk to.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::{Agent, AgentVersion, NewVersion, Saved};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
    tools::{DATA_NAMES, NAMES},
};

const MAX_NAME: usize = 80;
const MAX_INSTRUCTIONS: usize = 20_000;
const MAX_CATALOGS: usize = 50;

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
        latest_version: if a.owner == person {
            a.latest_version
        } else {
            a.published_version
        },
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

async fn check(app: &Shared, m: &Member, definition: &Definition) -> Result<()> {
    if definition.instructions.trim().is_empty()
        || definition.instructions.chars().count() > MAX_INSTRUCTIONS
    {
        return Err(Error::Invalid(format!(
            "instructions are 1 to {MAX_INSTRUCTIONS} characters"
        )));
    }
    if definition.tools.len() > 32 {
        return Err(Error::Invalid("select at most 32 tools".into()));
    }
    for tool in &definition.tools {
        if crate::web::TOOLS.iter().any(|(name, _)| *name == tool) && !app.web.available(tool) {
            return Err(Error::Invalid("a selected web tool is not enabled".into()));
        }
        if app.data.is_none() && DATA_NAMES.contains(&tool.as_str()) {
            return Err(Error::Invalid(format!(
                "the tool {tool} reads Loamz Data, which this server runs without"
            )));
        }
        if app.code.is_none() && tool == crate::code::NAME {
            return Err(Error::Invalid(
                "this server has no code interpreter configured".into(),
            ));
        }
        if !NAMES.contains(&tool.as_str()) && !app.mcp.tool_exists(&m.ws, tool).await? {
            return Err(Error::Invalid("a selected tool does not exist".into()));
        }
    }
    if app.data.is_none() && !definition.catalogs.is_empty() {
        return Err(Error::Invalid(
            "catalogs are Loamz Data's, which this server runs without".into(),
        ));
    }
    if definition.catalogs.len() > MAX_CATALOGS
        || definition
            .catalogs
            .iter()
            .any(|c| c.is_empty() || c.len() > 128 || c.contains(','))
    {
        return Err(Error::Invalid(format!(
            "catalogs are at most {MAX_CATALOGS} ids"
        )));
    }
    if definition.knowledge.len() > 16 {
        return Err(Error::Invalid("select at most 16 collections".into()));
    }
    for id in &definition.knowledge {
        if app.knowledge.store.get(&m.ws, id).await?.is_none() {
            return Err(Error::NotFound);
        }
    }
    Ok(())
}

/// The agent when the person may see it: theirs, or published in the workspace.
async fn visible(app: &Shared, m: &Member, id: &str) -> Result<Agent> {
    let agent = app.agents.get(&m.ws, id).await?.ok_or(Error::NotFound)?;
    if agent.owner == m.caller.subject || agent.published_version > 0 {
        Ok(agent)
    } else {
        Err(Error::NotFound)
    }
}

fn may_change(agent: &Agent, m: &Member) -> Result<()> {
    if agent.owner == m.caller.subject {
        return Ok(());
    }
    // Seen but not theirs: the answer for someone who can see it is that they may not change it.
    Err(Error::Invalid(
        "only the person who made an agent changes it".into(),
    ))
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
    responses((status = 200, description = "The catalogs.", body = CatalogList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"), (status = 503, description = "Loamz Data is not reachable.", body = Problem, content_type = "application/problem+json"))
)]
async fn catalogs(State(app): State<Shared>, m: Member) -> Result<Json<CatalogList>> {
    let Some(data) = &app.data else {
        return Ok(Json(CatalogList { items: vec![] }));
    };
    let token = data.token_for(&m.caller.token).await?;
    let found = data
        .unnarrowed(&token, &format!("/api/v1/workspaces/{}/securables", m.ws))
        .await
        .map_err(Error::Unavailable)?;
    let items = found["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["kind"] == "catalog")
        .filter_map(|c| {
            Some(CatalogView {
                id: c["id"].as_str()?.to_owned(),
                name: c["name"].as_str()?.to_owned(),
            })
        })
        .collect();
    Ok(Json(CatalogList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/tools", operation_id = "tools_list", tag = "agents", params(WorkspacePath),
    summary = "The tools an agent can be given.",
    responses((status = 200, description = "The tools.", body = ToolList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn tools(State(app): State<Shared>, m: Member) -> Result<Json<ToolList>> {
    let mut items: Vec<_> = [
        (
            "search_knowledge",
            "Finds relevant passages in the agent’s collections.",
        ),
        ("list_tables", "Lists the tables the agent may read."),
        (
            "describe_table",
            "The columns of a table the agent may read.",
        ),
        (
            "query",
            "Runs one SQL SELECT over tables the agent may read.",
        ),
    ]
    .into_iter()
    .chain([(crate::code::NAME, crate::code::DESCRIPTION)])
    .filter(|(name, _)| app.data.is_some() || !DATA_NAMES.contains(name))
    .filter(|(name, _)| app.code.is_some() || *name != crate::code::NAME)
    .map(|(name, description)| ToolView {
        name: name.into(),
        description: description.into(),
    })
    .collect();
    items.extend(
        crate::web::TOOLS
            .into_iter()
            .filter(|(name, _)| app.web.available(name))
            .map(|(name, description)| ToolView {
                name: name.into(),
                description: description.into(),
            }),
    );
    items.extend(
        app.mcp
            .tools(&m.ws)
            .await?
            .into_iter()
            .map(|(name, description)| ToolView { name, description }),
    );
    Ok(Json(ToolList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/agents", operation_id = "agents_list", tag = "agents", params(WorkspacePath),
    summary = "The agents of the workspace: the ones the caller made and the ones published to everyone.",
    responses((status = 200, description = "The agents, by name.", body = AgentList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<AgentList>> {
    let mut items = vec![];
    for a in app.agents.list(&m.ws, &m.caller.subject).await? {
        let mut item = view(&a, &m.caller.subject);
        if let Some(v) = app.agents.version(&a.id, item.latest_version).await? {
            item.summary = summary_of(&v.instructions);
        }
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
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The name is taken in this workspace.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    m: Member,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<AgentView>)> {
    if !m.standing.may_build() {
        return Err(Error::Invalid("a viewer cannot make agents".into()));
    }
    let req: NewAgent = parse(&body)?;
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(Error::Invalid(format!(
            "a name is 1 to {MAX_NAME} characters"
        )));
    }
    check(&app, &m, &req.definition).await?;
    let skills = crate::skills::resolve(&app.skills, &m.ws, &req.definition.skills).await?;
    let first = NewVersion {
        instructions: &req.definition.instructions,
        tools: &req.definition.tools,
        catalogs: &req.definition.catalogs,
        knowledge: &req.definition.knowledge,
        skills: &skills,
    };
    match app
        .agents
        .create(&m.ws, &m.caller.subject, name, &first)
        .await?
    {
        Saved::Done(agent) => Ok((StatusCode::CREATED, Json(view(&agent, &m.caller.subject)))),
        Saved::NameTaken => Err(Error::Conflict(format!(
            "an agent named {name} exists in this workspace"
        ))),
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/agents/{id}", operation_id = "agents_get", tag = "agents", params(AgentPath),
    summary = "An agent and its versions.",
    responses((status = 200, description = "The agent.", body = AgentDetail), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<AgentDetail>> {
    let agent = visible(&app, &m, &id).await?;
    let mine = agent.owner == m.caller.subject;
    let versions = app
        .agents
        .versions(&agent.id)
        .await?
        .into_iter()
        .filter(|v| mine || v.version == agent.published_version)
        .map(version_view)
        .collect();
    Ok(Json(AgentDetail {
        agent: view(&agent, &m.caller.subject),
        versions,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/agents/{id}", operation_id = "agents_save_version", tag = "agents", params(AgentPath), request_body = Definition,
    summary = "Save a new version of an agent. Only the person who made it can; nothing changes for the workspace until it is published.",
    responses(
        (status = 200, description = "The number of the new version.", body = SavedVersion),
        (status = 400, description = "The body is not valid, or the agent is not the caller's.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn save_version(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<Json<SavedVersion>> {
    let agent = visible(&app, &m, &id).await?;
    may_change(&agent, &m)?;
    let definition: Definition = parse(&body)?;
    check(&app, &m, &definition).await?;
    let skills = crate::skills::resolve(&app.skills, &m.ws, &definition.skills).await?;
    let v = NewVersion {
        instructions: &definition.instructions,
        tools: &definition.tools,
        catalogs: &definition.catalogs,
        knowledge: &definition.knowledge,
        skills: &skills,
    };
    let version = app
        .agents
        .add_version(&agent, &v, &m.caller.subject)
        .await?;
    Ok(Json(SavedVersion { version }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/agents/{id}/publish", operation_id = "agents_publish", tag = "agents", params(AgentPath), request_body = Publish,
    summary = "Publish a version for the workspace to talk to, or with version 0 take the agent back. The agent's owner or a workspace admin.",
    responses(
        (status = 204, description = "Done."),
        (status = 400, description = "There is no such version, or the caller may not publish.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn publish(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<StatusCode> {
    let agent = visible(&app, &m, &id).await?;
    if agent.owner != m.caller.subject && m.standing != crate::member::Standing::Admin {
        return Err(Error::Invalid(
            "only the person who made an agent, or a workspace admin, publishes it".into(),
        ));
    }
    let req: Publish = parse(&body)?;
    if req.version != 0 && app.agents.version(&agent.id, req.version).await?.is_none() {
        return Err(Error::Invalid(format!(
            "the agent has no version {}",
            req.version
        )));
    }
    app.agents
        .publish(&agent, req.version, &m.caller.subject)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/agents/{id}", operation_id = "agents_delete", tag = "agents", params(AgentPath),
    summary = "Delete an agent with its versions. The agent's owner or a workspace admin. Conversations that used it stay, with the plain assistant.",
    responses(
        (status = 204, description = "Deleted."),
        (status = 400, description = "The caller may not delete it.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    let agent = visible(&app, &m, &id).await?;
    if agent.owner != m.caller.subject && m.standing != crate::member::Standing::Admin {
        return Err(Error::Invalid(
            "only the person who made an agent, or a workspace admin, deletes it".into(),
        ));
    }
    app.agents.delete(&agent, &m.caller.subject).await?;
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
