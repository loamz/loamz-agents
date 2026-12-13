//! Skills in a run: pinning the versions an agent saves, and the tool that loads one on demand.

//! Workspace skill catalog and the tool for an agent's pinned skill versions.

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use loamz_agents_stores::{SkillRef, Skills};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc};

use super::api::{MAX_ATTACHMENTS, SkillDetail};
use super::builtin::builtin;
use super::markdown::valid_name;
use crate::error::{Error, Result};

pub(crate) async fn resolve(
    store: &Skills,
    workspace: &str,
    names: &[String],
) -> Result<Vec<SkillRef>> {
    if names.len() > MAX_ATTACHMENTS {
        return Err(Error::Invalid("select at most 16 skills".into()));
    }
    let mut seen = HashSet::new();
    let mut references = Vec::new();
    for name in names {
        if !valid_name(name) || !seen.insert(name) {
            return Err(Error::Invalid("select distinct, plain skill names".into()));
        }
        let pinned = if let Some(skill) = builtin(name) {
            skill.reference()
        } else {
            store
                .published(workspace, name)
                .await?
                .ok_or(Error::NotFound)?
        };
        references.push(pinned);
    }
    Ok(references)
}

pub(crate) async fn pinned(
    store: &Skills,
    workspace: &str,
    reference: &SkillRef,
    with_markdown: bool,
) -> Result<Option<SkillDetail>> {
    if reference.id.starts_with("builtin:") {
        return Ok(builtin(&reference.name)
            .filter(|skill| skill.reference() == *reference)
            .map(|skill| SkillDetail {
                skill: skill.info(),
                markdown: if with_markdown {
                    skill.markdown.into()
                } else {
                    String::new()
                },
            }));
    }
    Ok(store
        .attached(workspace, reference, with_markdown)
        .await?
        .map(SkillDetail::from))
}

/// Describe only the skills still visible to this workspace. Full text is fetched on demand.
pub(crate) async fn for_run(
    store: &Skills,
    workspace: &str,
    references: &[SkillRef],
    instructions: &mut String,
) -> Result<Option<Arc<dyn Tool>>> {
    let mut descriptors = Vec::new();
    let mut visible = Vec::new();
    for reference in references {
        if let Some(skill) = pinned(store, workspace, reference, false).await? {
            descriptors
                .push(json!({"name": skill.skill.name, "description": skill.skill.description}));
            visible.push(reference.clone());
        }
    }
    if visible.is_empty() {
        return Ok(None);
    }
    instructions.push_str(
        "\n\nAvailable skills (call read_skill with the name to load the instructions):\n",
    );
    instructions.push_str(&json!(descriptors).to_string());
    Ok(Some(Arc::new(ReadSkill {
        store: store.clone(),
        workspace: workspace.into(),
        selected: visible,
    })))
}

pub(crate) struct ReadSkill {
    pub(super) store: Skills,
    pub(super) workspace: String,
    pub(super) selected: Vec<SkillRef>,
}

#[async_trait]
impl Tool for ReadSkill {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: TOOL_NAME.into(),
            description: TOOL_DESCRIPTION.into(),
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
        let absent = || ToolError::Failed("the skill is not attached or is unavailable".into());
        let name = arguments["name"].as_str().ok_or_else(absent)?;
        let reference = self
            .selected
            .iter()
            .find(|reference| reference.name == name)
            .ok_or_else(absent)?;
        pinned(&self.store, &self.workspace, reference, true)
            .await
            .map_err(|_| absent())?
            .map(|skill| skill.markdown.into())
            .ok_or_else(absent)
    }
}

pub(crate) const TOOL_NAME: &str = "read_skill";

pub(crate) const TOOL_DESCRIPTION: &str =
    "Reads the full instructions of a skill attached to this agent version.";
