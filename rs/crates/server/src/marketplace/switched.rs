//! What a person has switched on in the marketplace, as instructions and tools for a run.

//! The marketplace: what Loamz ships (skills, tools, connectors, agent templates, plugins) as a read-only catalog, and what each person
//! has switched on from it, with the choice (allow, ask, block) for each group of an item's abilities. Reading may start as allowed;
//! writing and deleting never do unless the person says so. The catalog is data in `catalog/marketplace.json`, so a listing is added
//! by editing that file, not code.

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use serde_json::{Value, json};
use std::sync::Arc;

use super::{
    api::installed,
    catalog::{Choice, Group, Kind, Listing, find},
};
use crate::{error::Result, state::Shared};

/// The engine tool a marketplace tool is, where the engine has one. A marketplace tool the engine does not have is not given.
pub(crate) const ENGINE_TOOLS: [(&str, &str); 2] =
    [("web-search", "web_search"), ("read-page", "web_fetch")];

pub(crate) const SKILLS_INTRO: &str = "\n\nThe person has these skills. When a task matches one, call use_skill with its name to load the full instructions, then follow them:\n";

/// What the plain assistant gets from what the person switched on: the engine tools they allow (a group they left as ask or block
/// is not given, because a chat has no place to ask yet), a line per skill for the system message, and the tool that loads a skill.
pub(crate) struct Switched {
    pub tool_names: Vec<String>,
    pub instructions: Option<String>,
    pub skill_tool: Option<Arc<dyn Tool>>,
}

pub(crate) async fn switched_on(app: &Shared, workspace: &str, person: &str) -> Result<Switched> {
    let mut tool_names = vec![];
    let mut skills: Vec<&'static Listing> = vec![];
    for install in app.installs.list(workspace, person).await? {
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
pub(crate) struct UseSkill(Vec<&'static Listing>);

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

    fn rules(&self) -> loamz_agents_kernel::Rules {
        loamz_agents_kernel::Rules::READ
    }

    async fn call(
        &self,
        _: &str,
        arguments: Value,
    ) -> std::result::Result<loamz_agents_kernel::Answer, ToolError> {
        let wanted = arguments["name"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        self.0
            .iter()
            .find(|s| s.id == wanted || s.name.to_lowercase() == wanted)
            .map(|s| s.instructions.clone().into())
            .ok_or_else(|| ToolError::Failed("the person has not switched that skill on".into()))
    }
}
