//! What the marketplace offers and how an item is set up.

//! The marketplace: what Loamz ships (skills, tools, connectors, agent templates, plugins) as a read-only catalog, and what each person
//! has switched on from it, with the choice (allow, ask, block) for each group of an item's abilities. Reading may start as allowed;
//! writing and deleting never do unless the person says so. The catalog is data in `catalog/marketplace.json`, so a listing is added
//! by editing that file, not code.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};
use utoipa::ToSchema;

use super::switched::ENGINE_TOOLS;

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
pub(crate) struct Data {
    pub(super) categories: Vec<String>,
    pub(super) items: Vec<Listing>,
}

pub(crate) fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        offered(
            serde_json::from_str(include_str!("../../catalog/marketplace.json"))
                .unwrap_or_default(),
        )
    })
}

/// Leaves out the tools the engine does not have, also where a plugin or template bundles them: adding one would do nothing. A tool
/// is shown once it is in `ENGINE_TOOLS`.
fn offered(mut data: Data) -> Data {
    let (shown, hidden): (Vec<_>, Vec<_>) = data
        .items
        .into_iter()
        .partition(|i| i.kind != Kind::Tool || ENGINE_TOOLS.iter().any(|(id, _)| *id == i.id));
    data.items = shown;
    for item in &mut data.items {
        item.includes
            .retain(|id| !hidden.iter().any(|tool| tool.id == *id));
    }
    data
}

pub(crate) fn find(id: &str) -> Option<&'static Listing> {
    data().items.iter().find(|i| i.id == id)
}

pub(crate) fn start(item: &Listing) -> BTreeMap<Group, Choice> {
    item.permissions
        .iter()
        .map(|p| (p.group, p.default))
        .collect()
}
