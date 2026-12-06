//! The marketplace: what Loamz ships (skills, tools, connectors, agent templates, plugins) as a read-only catalog, and what each person
//! has switched on from it, with the choice (allow, ask, block) for each group of an item's abilities. Reading may start as allowed;
//! writing and deleting never do unless the person says so. The catalog is data in `catalog/marketplace.json`, so a listing is added
//! by editing that file, not code.

use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};

use async_trait::async_trait;
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use loamz_agents_stores::Install as Stored;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
};

/// What one group of an item's abilities covers.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Read,
    Write,
    Delete,
}

/// What the person allows for a group.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Allow,
    Ask,
    Block,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Skill,
    Tool,
    Connector,
    Agent,
    Plugin,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    Verified,
    Publisher,
    Community,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct Permission {
    pub group: Group,
    /// What the group lets the item do, in plain words.
    pub label: String,
    /// What the group starts as.
    pub default: Choice,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct Listing {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub tagline: String,
    pub description: String,
    pub icon: String,
    pub category: String,
    pub publisher: String,
    pub trust: Trust,
    pub permissions: Vec<Permission>,
    /// What must be connected first, like `oauth:google`.
    pub needs: Option<String>,
    /// Who sees the data the item handles.
    pub data_seen_by: Vec<String>,
    /// For a connector: the vendor-hosted MCP server it connects to.
    pub mcp_url: Option<String>,
    pub publisher_url: Option<String>,
    pub icon_url: Option<String>,
    /// When the vendor's own documentation was last read for this entry.
    pub checked_on: Option<String>,
    /// Which group each of the server's tools belongs to; a tool not listed counts as `write`.
    pub tools: BTreeMap<String, Group>,
    /// For a plugin: the ids it bundles. Adding it adds them together.
    pub includes: Vec<String>,
    /// What it lets an agent do in plain words (`email`, `calendar`, ...), so a template can ask for a capability.
    pub provides: Vec<String>,
    /// For an agent template: the capabilities it works best with.
    pub wants: Vec<String>,
    /// For an agent template: the name its form is filled with.
    pub agent_name: String,
    /// For an agent template: its one-line job.
    pub role: String,
    /// For an agent template its standing instructions; for a skill its full instructions (left out of the list, in the single listing).
    pub instructions: String,
    pub version: String,
    pub added_at: String,
}

#[derive(Default, Deserialize)]
struct Data {
    categories: Vec<String>,
    items: Vec<Listing>,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../catalog/marketplace.json")).unwrap_or_default()
    })
}

fn find(id: &str) -> Option<&'static Listing> {
    data().items.iter().find(|i| i.id == id)
}

fn start(item: &Listing) -> BTreeMap<Group, Choice> {
    item.permissions
        .iter()
        .map(|p| (p.group, p.default))
        .collect()
}

#[derive(Serialize, ToSchema)]
struct Catalog {
    items: Vec<Listing>,
    categories: Vec<String>,
}

#[derive(Serialize, ToSchema)]
struct Installed {
    /// The id of the listing.
    id: String,
    permissions: BTreeMap<Group, Choice>,
    enabled: bool,
    added_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct InstalledList {
    items: Vec<Installed>,
}

#[derive(Default, Deserialize, ToSchema)]
struct NewInstall {
    /// The person's choices; a group left out starts as the listing says.
    #[serde(default)]
    permissions: BTreeMap<Group, Choice>,
}

#[derive(Deserialize, ToSchema)]
struct InstallChange {
    enabled: Option<bool>,
    /// Groups to change; the others keep their choice.
    permissions: Option<BTreeMap<Group, Choice>>,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct ItemPath {
    ws: String,
    /// The id of a listing.
    item: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct Filter {
    kind: Option<Kind>,
    category: Option<String>,
    /// Words in the name, tagline or description.
    q: Option<String>,
    /// `recommended` (the order of the catalog), `newest` or `name`.
    sort: Option<String>,
}

fn installed(s: Stored) -> Result<Installed> {
    Ok(Installed {
        id: s.item,
        permissions: serde_json::from_str(&s.permissions).map_err(|_| Error::Internal)?,
        enabled: s.enabled,
        added_ms: s.installed_ms,
    })
}

fn text(choices: &BTreeMap<Group, Choice>) -> Result<String> {
    serde_json::to_string(choices).map_err(|_| Error::Internal)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/marketplace", operation_id = "marketplace_list", tag = "marketplace", params(WorkspacePath, Filter),
    summary = "The catalog, narrowed by kind, category or words. Skills come without their full instructions.",
    responses(
        (status = 200, description = "The listings and the categories of the catalog.", body = Catalog),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn list(_: Member, Query(f): Query<Filter>) -> Json<Catalog> {
    let words =
        f.q.as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(str::to_lowercase);
    let mut items: Vec<Listing> = data()
        .items
        .iter()
        .filter(|i| f.kind.is_none_or(|k| i.kind == k))
        .filter(|i| f.category.as_deref().is_none_or(|c| i.category == c))
        .filter(|i| {
            words.as_ref().is_none_or(|w| {
                [&i.name, &i.tagline, &i.description]
                    .iter()
                    .any(|t| t.to_lowercase().contains(w))
            })
        })
        .cloned()
        .map(|mut i| {
            if i.kind == Kind::Skill {
                i.instructions.clear();
            }
            i
        })
        .collect();
    match f.sort.as_deref() {
        Some("newest") => items.sort_by(|a, b| b.added_at.cmp(&a.added_at)),
        Some("name") => items.sort_by_key(|i| i.name.to_lowercase()),
        _ => {}
    }
    let mut categories = data().categories.clone();
    for i in &items {
        if !categories.contains(&i.category) {
            categories.push(i.category.clone());
        }
    }
    Json(Catalog { items, categories })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/marketplace/{item}", operation_id = "marketplace_get", tag = "marketplace", params(ItemPath),
    summary = "One listing, with a skill's full instructions.",
    responses(
        (status = 200, description = "The listing.", body = Listing),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such listing, or the workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn get(_: Member, Path((_, item)): Path<(String, String)>) -> Result<Json<Listing>> {
    find(&item).cloned().map(Json).ok_or(Error::NotFound)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/me/installs", operation_id = "installs_list", tag = "marketplace", params(WorkspacePath),
    summary = "What the person has switched on, in the order they added it.",
    responses(
        (status = 200, description = "The installs.", body = InstalledList),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn mine(State(app): State<Shared>, m: Member) -> Result<Json<InstalledList>> {
    let items = app.installs.list(&m.ws, &m.caller.subject).await?;
    Ok(Json(InstalledList {
        items: items.into_iter().map(installed).collect::<Result<_>>()?,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/me/installs/{item}", operation_id = "installs_put", tag = "marketplace", params(ItemPath), request_body(content = NewInstall, description = "Optional."),
    summary = "Switches an item on with the person's choices. A plugin adds what it bundles with the safe starting choices.",
    responses(
        (status = 200, description = "The install.", body = Installed),
        (status = 400, description = "The item needs a connected account first, or the body is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such listing, or the workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn put(
    State(app): State<Shared>,
    m: Member,
    Path((_, item)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<Json<Installed>> {
    let listing = find(&item).ok_or(Error::NotFound)?;
    let given: NewInstall = if body.is_empty() {
        NewInstall::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?
    };
    if listing.needs.is_some() {
        return Err(Error::Invalid(format!(
            "{} needs a connected account first, and connecting is not available yet.",
            listing.name
        )));
    }
    let chosen: BTreeMap<Group, Choice> = listing
        .permissions
        .iter()
        .map(|p| {
            (
                p.group,
                given
                    .permissions
                    .get(&p.group)
                    .copied()
                    .unwrap_or(p.default),
            )
        })
        .collect();
    let have: Vec<String> = app
        .installs
        .list(&m.ws, &m.caller.subject)
        .await?
        .into_iter()
        .map(|i| i.item)
        .collect();
    let mut rows = vec![(listing.id.clone(), text(&chosen)?)];
    if listing.kind == Kind::Plugin {
        // What it bundles starts with the safe choices; apps wait for their sign-in, so they are not added here.
        for inner in listing.includes.iter().filter_map(|id| find(id)) {
            if inner.kind != Kind::Connector && !have.contains(&inner.id) {
                rows.push((inner.id.clone(), text(&start(inner))?));
            }
        }
    }
    let rows: Vec<(&str, &str, bool)> = rows
        .iter()
        .map(|(i, p)| (i.as_str(), p.as_str(), true))
        .collect();
    app.installs
        .put(&m.ws, &m.caller.subject, "install.add", &rows)
        .await?;
    one(&app, &m, &item).await
}

#[utoipa::path(
    patch, path = "/api/v1/workspaces/{ws}/me/installs/{item}", operation_id = "installs_change", tag = "marketplace", params(ItemPath), request_body = InstallChange,
    summary = "Switches an added item on or off, or changes what it may do, without adding it again.",
    responses(
        (status = 200, description = "The install now.", body = Installed),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The person has not added that item, or the workspace is not theirs.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn change(
    State(app): State<Shared>,
    m: Member,
    Path((_, item)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<Json<Installed>> {
    let req: InstallChange = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    let mut current = installed(
        app.installs
            .list(&m.ws, &m.caller.subject)
            .await?
            .into_iter()
            .find(|i| i.item == item)
            .ok_or(Error::NotFound)?,
    )?;
    if let Some(enabled) = req.enabled {
        current.enabled = enabled;
    }
    if let Some(new) = req.permissions {
        let allowed: Vec<Group> = find(&item)
            .map(|l| l.permissions.iter().map(|p| p.group).collect())
            .unwrap_or_default();
        current
            .permissions
            .extend(new.into_iter().filter(|(g, _)| allowed.contains(g)));
    }
    app.installs
        .put(
            &m.ws,
            &m.caller.subject,
            "install.change",
            &[(&item, &text(&current.permissions)?, current.enabled)],
        )
        .await?;
    one(&app, &m, &item).await
}

async fn one(app: &Shared, m: &Member, item: &str) -> Result<Json<Installed>> {
    app.installs
        .list(&m.ws, &m.caller.subject)
        .await?
        .into_iter()
        .find(|i| i.item == item)
        .map(installed)
        .transpose()?
        .map(Json)
        .ok_or(Error::NotFound)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/me/installs/{item}", operation_id = "installs_remove", tag = "marketplace", params(ItemPath),
    summary = "Takes an item away.",
    responses(
        (status = 204, description = "Removed."),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The person has not added that item, or the workspace is not theirs.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn remove(
    State(app): State<Shared>,
    m: Member,
    Path((_, item)): Path<(String, String)>,
) -> Result<StatusCode> {
    if app.installs.remove(&m.ws, &m.caller.subject, &item).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

/// The engine tool a marketplace tool is, where the engine has one. A marketplace tool the engine does not have is not given.
const ENGINE_TOOLS: [(&str, &str); 2] = [("web-search", "web_search"), ("read-page", "web_fetch")];

const SKILLS_INTRO: &str = "\n\nThe person has these skills. When a task matches one, call use_skill with its name to load the full instructions, then follow them:\n";

/// What the plain assistant gets from what the person switched on: the engine tools they allow (a group they left as ask or block
/// is not given, because a chat has no place to ask yet), a line per skill for the system message, and the tool that loads a skill.
pub(crate) struct Switched {
    pub tool_names: Vec<String>,
    pub instructions: Option<String>,
    pub skill_tool: Option<Arc<dyn Tool>>,
}

pub(crate) async fn switched_on(app: &Shared, m: &Member) -> Result<Switched> {
    let mut tool_names = vec![];
    let mut skills: Vec<&'static Listing> = vec![];
    for install in app.installs.list(&m.ws, &m.caller.subject).await? {
        let (Some(listing), true) = (find(&install.item), install.enabled) else {
            continue;
        };
        let choices = installed(install)?.permissions;
        match listing.kind {
            Kind::Skill => skills.push(listing),
            Kind::Tool => {
                let engine = ENGINE_TOOLS.iter().find(|(id, _)| *id == listing.id);
                if let Some((_, name)) = engine
                    && choices.get(&Group::Read) == Some(&Choice::Allow)
                {
                    tool_names.push((*name).to_owned());
                }
            }
            _ => {}
        }
    }
    let lines: Vec<String> = skills
        .iter()
        .map(|s| format!("- {}: {}", s.name, s.description))
        .collect();
    Ok(Switched {
        tool_names,
        instructions: (!lines.is_empty())
            .then(|| format!("{}{}", SKILLS_INTRO.trim_start(), lines.join("\n"))),
        skill_tool: (!skills.is_empty()).then(|| Arc::new(UseSkill(skills)) as Arc<dyn Tool>),
    })
}

/// Loads the full instructions of a skill the person switched on.
struct UseSkill(Vec<&'static Listing>);

#[async_trait]
impl Tool for UseSkill {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "use_skill".into(),
            description: "Loads the full instructions of one of the person's skills, by its name."
                .into(),
            parameters: json!({"type": "object", "properties": {"name": {"type": "string"}},
                "required": ["name"], "additionalProperties": false}),
        }
    }

    async fn call(&self, arguments: Value) -> std::result::Result<String, ToolError> {
        let wanted = arguments["name"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        self.0
            .iter()
            .find(|s| s.id == wanted || s.name.to_lowercase() == wanted)
            .map(|s| s.instructions.clone())
            .ok_or_else(|| ToolError("the person has not switched that skill on".into()))
    }
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/marketplace", list)
        .get("/api/v1/workspaces/{ws}/marketplace/{item}", get)
        .get("/api/v1/workspaces/{ws}/me/installs", mine)
        .put("/api/v1/workspaces/{ws}/me/installs/{item}", put)
        .patch("/api/v1/workspaces/{ws}/me/installs/{item}", change)
        .delete("/api/v1/workspaces/{ws}/me/installs/{item}", remove)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(list, get, mine, put, change, remove),
    components(schemas(Problem))
)]
pub struct Doc;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_catalog_reads_and_never_starts_changes_as_allowed() {
        assert!(data().items.len() > 40);
        for i in &data().items {
            assert!(i.tagline.chars().count() <= 80, "{} tagline", i.id);
            for p in &i.permissions {
                assert!(
                    p.group == Group::Read || p.default != Choice::Allow,
                    "{} {:?}",
                    i.id,
                    p.group
                );
            }
            for inner in &i.includes {
                assert!(find(inner).is_some(), "{} includes {inner}", i.id);
            }
        }
    }
}
