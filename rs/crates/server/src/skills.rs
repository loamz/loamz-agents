//! Workspace skill catalog and the tool for an agent's pinned skill versions.

use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
};

use async_trait::async_trait;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use loamz_agents_stores::{NewSkill, Skill, SkillInfo, SkillRef, Skills};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
};

const MAX_SKILL: usize = 32 << 10;
const MAX_ATTACHMENTS: usize = 16;
const BUILTINS: [&str; 6] = [
    include_str!("../skills/api-testing.md"),
    include_str!("../skills/code-review.md"),
    include_str!("../skills/data-analysis.md"),
    include_str!("../skills/debugging.md"),
    include_str!("../skills/project-planning.md"),
    include_str!("../skills/web-research.md"),
];

pub const TOOL_NAME: &str = "read_skill";
pub const TOOL_DESCRIPTION: &str =
    "Reads the full instructions of a skill attached to this agent version.";

#[derive(Deserialize)]
struct FrontMatter {
    name: String,
    description: String,
}

fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

fn parse(markdown: &str) -> Result<FrontMatter> {
    let invalid = || {
        Error::Invalid(
            "supply a SKILL.md with YAML name, description and a Markdown body, at most 32 KiB"
                .into(),
        )
    };
    if markdown.len() > MAX_SKILL || markdown.contains('\0') {
        return Err(invalid());
    }
    let mut lines = markdown.split_inclusive('\n');
    if lines.next().map(str::trim_end) != Some("---") {
        return Err(invalid());
    }
    let mut header = String::new();
    for line in lines.by_ref() {
        if line.trim_end() == "---" {
            let metadata: FrontMatter = yaml_serde::from_str(&header).map_err(|_| invalid())?;
            if !valid_name(&metadata.name)
                || metadata.description.trim().is_empty()
                || metadata.description.chars().count() > 500
                || metadata.description.chars().any(char::is_control)
                || !lines.any(|line| !line.trim().is_empty())
            {
                return Err(invalid());
            }
            return Ok(metadata);
        }
        if header.len() + line.len() > 4096 {
            return Err(invalid());
        }
        header.push_str(line);
    }
    Err(invalid())
}

struct Builtin {
    metadata: FrontMatter,
    id: String,
    markdown: &'static str,
}

fn builtins() -> &'static [Builtin] {
    static CATALOG: OnceLock<Vec<Builtin>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        BUILTINS
            .into_iter()
            .filter_map(|markdown| {
                let metadata = parse(markdown).ok()?;
                Some(Builtin {
                    metadata,
                    id: format!("builtin:{:x}", Sha256::digest(markdown.as_bytes())),
                    markdown,
                })
            })
            .collect()
    })
}

impl Builtin {
    fn reference(&self) -> SkillRef {
        SkillRef {
            id: self.id.clone(),
            name: self.metadata.name.clone(),
            version: 1,
        }
    }

    fn info(&self) -> SkillSummary {
        SkillSummary {
            name: self.metadata.name.clone(),
            description: self.metadata.description.clone(),
            version: 1,
            published_version: 1,
            mine: false,
            builtin: true,
        }
    }
}

fn builtin(name: &str) -> Option<&'static Builtin> {
    builtins().iter().find(|skill| skill.metadata.name == name)
}

#[derive(Serialize, ToSchema)]
struct SkillSummary {
    name: String,
    description: String,
    version: i64,
    /// Zero means the workspace has no published version.
    published_version: i64,
    mine: bool,
    builtin: bool,
}

impl From<SkillInfo> for SkillSummary {
    fn from(skill: SkillInfo) -> Self {
        Self {
            name: skill.reference.name,
            description: skill.description,
            version: skill.reference.version,
            published_version: skill.published_version,
            mine: skill.mine,
            builtin: false,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct SkillDetail {
    #[serde(flatten)]
    skill: SkillSummary,
    markdown: String,
}

impl From<Skill> for SkillDetail {
    fn from(skill: Skill) -> Self {
        Self {
            skill: skill.info.into(),
            markdown: skill.markdown,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct SkillList {
    items: Vec<SkillSummary>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct SkillMarkdown {
    /// The original SKILL.md, including name and description in YAML front matter.
    #[schema(max_length = 32_768)]
    markdown: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PublishSkill {
    /// The version to publish, or zero to unpublish.
    version: i64,
}

#[derive(Serialize, ToSchema)]
struct SavedSkillVersion {
    version: i64,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct Scope {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct SkillPath {
    ws: String,
    name: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct SkillVersionPath {
    ws: String,
    name: String,
    version: i64,
}

fn request<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|_| Error::Invalid("the skill request is invalid".into()))
}

fn may_write(m: &Member) -> Result<()> {
    if !m.standing.may_build() {
        return Err(Error::NotFound);
    }
    Ok(())
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/skills", operation_id = "skills_list", tag = "skills", params(Scope),
    responses((status = 200, description = "Built-in and visible workspace skills.", body = SkillList),
    (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
    (status = 404, description = "Workspace is not visible.", body = Problem, content_type = "application/problem+json")))]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<SkillList>> {
    let mut items: Vec<_> = builtins().iter().map(Builtin::info).collect();
    items.extend(
        app.skills
            .list(&m.ws, &m.caller.subject)
            .await?
            .into_iter()
            .map(SkillSummary::from),
    );
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Json(SkillList { items }))
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/skills", operation_id = "skills_create", tag = "skills", params(Scope), request_body = SkillMarkdown,
    responses((status = 201, description = "An unpublished first version.", body = SkillDetail),
    (status = 400, description = "Invalid skill Markdown.", body = Problem, content_type = "application/problem+json"),
    (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
    (status = 404, description = "Workspace or action is not visible.", body = Problem, content_type = "application/problem+json"),
    (status = 409, description = "The name is already in use.", body = Problem, content_type = "application/problem+json")))]
async fn create(
    State(app): State<Shared>,
    m: Member,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<SkillDetail>)> {
    may_write(&m)?;
    let body: SkillMarkdown = request(&body)?;
    let meta = parse(&body.markdown)?;
    let saved = NewSkill {
        name: &meta.name,
        description: &meta.description,
        markdown: &body.markdown,
    };
    if builtin(&meta.name).is_some() || !app.skills.create(&m.ws, &m.caller.subject, &saved).await?
    {
        return Err(Error::Conflict("the skill name is already in use".into()));
    }
    let skill = SkillSummary {
        name: meta.name,
        description: meta.description,
        version: 1,
        published_version: 0,
        mine: true,
        builtin: false,
    };
    Ok((
        StatusCode::CREATED,
        Json(SkillDetail {
            skill,
            markdown: body.markdown,
        }),
    ))
}

async fn known(app: &Shared, m: &Member, name: &str, version: i64) -> Result<Json<SkillDetail>> {
    if let Some(skill) = builtin(name).filter(|_| matches!(version, 0 | 1)) {
        return Ok(Json(SkillDetail {
            skill: skill.info(),
            markdown: skill.markdown.into(),
        }));
    }
    app.skills
        .get(&m.ws, &m.caller.subject, name, version)
        .await?
        .map(|skill| Json(skill.into()))
        .ok_or(Error::NotFound)
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/skills/{name}", operation_id = "skills_get", tag = "skills", params(SkillPath),
    responses((status = 200, description = "The latest visible version.", body = SkillDetail),
    (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
    (status = 404, description = "The skill is not visible.", body = Problem, content_type = "application/problem+json")))]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, name)): Path<(String, String)>,
) -> Result<Json<SkillDetail>> {
    known(&app, &m, &name, 0).await
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/skills/{name}/versions/{version}", operation_id = "skills_get_version", tag = "skills", params(SkillVersionPath),
    responses((status = 200, description = "The requested version.", body = SkillDetail),
    (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
    (status = 404, description = "The version is not visible.", body = Problem, content_type = "application/problem+json")))]
async fn version(
    State(app): State<Shared>,
    m: Member,
    Path((_, name, version)): Path<(String, String, String)>,
) -> Result<Json<SkillDetail>> {
    let version: i64 = version.parse().map_err(|_| Error::NotFound)?;
    if version < 1 {
        return Err(Error::NotFound);
    }
    known(&app, &m, &name, version).await
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/skills/{name}/versions", operation_id = "skills_save_version", tag = "skills", params(SkillPath), request_body = SkillMarkdown,
    responses((status = 201, description = "An unpublished version was saved.", body = SavedSkillVersion),
    (status = 400, description = "Invalid skill Markdown.", body = Problem, content_type = "application/problem+json"),
    (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
    (status = 404, description = "The skill is not owned by the caller.", body = Problem, content_type = "application/problem+json")))]
async fn save(
    State(app): State<Shared>,
    m: Member,
    Path((_, name)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<SavedSkillVersion>)> {
    may_write(&m)?;
    let owned = app.skills.get(&m.ws, &m.caller.subject, &name, 0).await?;
    if !owned.is_some_and(|skill| skill.info.mine) {
        return Err(Error::NotFound);
    }
    let body: SkillMarkdown = request(&body)?;
    let meta = parse(&body.markdown)?;
    if meta.name != name {
        return Err(Error::Invalid("the skill name cannot change".into()));
    }
    let saved = NewSkill {
        name: &name,
        description: &meta.description,
        markdown: &body.markdown,
    };
    let version = app
        .skills
        .save(&m.ws, &m.caller.subject, &saved)
        .await?
        .ok_or(Error::NotFound)?;
    Ok((StatusCode::CREATED, Json(SavedSkillVersion { version })))
}

#[utoipa::path(put, path = "/api/v1/workspaces/{ws}/skills/{name}/published", operation_id = "skills_publish", tag = "skills", params(SkillPath), request_body = PublishSkill,
    responses((status = 204, description = "Publication changed."),
    (status = 400, description = "Invalid request.", body = Problem, content_type = "application/problem+json"),
    (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
    (status = 404, description = "The skill or version is not available to the caller.", body = Problem, content_type = "application/problem+json")))]
async fn publish(
    State(app): State<Shared>,
    m: Member,
    Path((_, name)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<StatusCode> {
    may_write(&m)?;
    let request: PublishSkill = request(&body)?;
    if !app
        .skills
        .publish(&m.ws, &m.caller.subject, &name, request.version)
        .await?
    {
        return Err(Error::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, path = "/api/v1/workspaces/{ws}/skills/{name}", operation_id = "skills_delete", tag = "skills", params(SkillPath),
    responses((status = 204, description = "Skill deleted."),
    (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
    (status = 404, description = "The skill is not owned by the caller.", body = Problem, content_type = "application/problem+json")))]
async fn delete(
    State(app): State<Shared>,
    m: Member,
    Path((_, name)): Path<(String, String)>,
) -> Result<StatusCode> {
    may_write(&m)?;
    if !app.skills.delete(&m.ws, &m.caller.subject, &name).await? {
        return Err(Error::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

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

async fn pinned(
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

struct ReadSkill {
    store: Skills,
    workspace: String,
    selected: Vec<SkillRef>,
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

    async fn call(&self, arguments: Value) -> std::result::Result<String, ToolError> {
        let absent = || ToolError("the skill is not attached or is unavailable".into());
        let name = arguments["name"].as_str().ok_or_else(absent)?;
        let reference = self
            .selected
            .iter()
            .find(|reference| reference.name == name)
            .ok_or_else(absent)?;
        pinned(&self.store, &self.workspace, reference, true)
            .await
            .map_err(|_| absent())?
            .map(|skill| skill.markdown)
            .ok_or_else(absent)
    }
}

pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/skills", list)
        .post("/api/v1/workspaces/{ws}/skills", create)
        .get("/api/v1/workspaces/{ws}/skills/{name}", get)
        .delete("/api/v1/workspaces/{ws}/skills/{name}", delete)
        .get(
            "/api/v1/workspaces/{ws}/skills/{name}/versions/{version}",
            version,
        )
        .post("/api/v1/workspaces/{ws}/skills/{name}/versions", save)
        .put("/api/v1/workspaces/{ws}/skills/{name}/published", publish)
}

#[derive(OpenApi)]
#[openapi(
    paths(list, create, get, version, save, publish, delete),
    components(schemas(
        SkillList,
        SkillSummary,
        SkillDetail,
        SkillMarkdown,
        SavedSkillVersion,
        PublishSkill
    ))
)]
pub struct Doc;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_is_valid_and_has_real_instructions() {
        assert_eq!(builtins().len(), BUILTINS.len());
        assert!(builtins().iter().all(|skill| skill.markdown.len() > 1000));
    }

    #[test]
    fn requires_bounded_skill_front_matter_and_a_body() {
        assert!(parse("---\r\nname: metrics-review\r\ndescription: Compare denominators\r\n---\r\n# Review").is_ok());
        for markdown in [
            "# no metadata",
            "---\nname: bad\n---\n# Skill",
            "---\nname: ../secret\ndescription: bad\n---\n# Skill",
            "---\nname: bad\ndescription: bad\n---\n",
            "---\nname: good\nname: duplicate\ndescription: bad\n---\n# Skill",
        ] {
            assert!(parse(markdown).is_err(), "{markdown}");
        }
        assert!(parse(&"x".repeat(MAX_SKILL + 1)).is_err());
    }
}
