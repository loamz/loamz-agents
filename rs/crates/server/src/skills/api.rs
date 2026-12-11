//! The HTTP side of skills: reads requests, builds responses.

//! Workspace skill catalog and the tool for an agent's pinned skill versions.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::{NewSkill, Skill, SkillInfo};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::builtin::{Builtin, builtin, builtins};
use super::markdown::parse;
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

pub(super) const MAX_ATTACHMENTS: usize = 16;

#[derive(Serialize, ToSchema)]
pub(super) struct SkillSummary {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) version: i64,
    /// Zero means the workspace has no published version.
    pub(super) published_version: i64,
    pub(super) mine: bool,
    pub(super) builtin: bool,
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
pub(super) struct SkillDetail {
    #[serde(flatten)]
    pub(super) skill: SkillSummary,
    pub(super) markdown: String,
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
    Unauthorized,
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
    Unauthorized,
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
    Unauthorized,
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
    Unauthorized,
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
    Unauthorized,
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
    Unauthorized,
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
    Unauthorized,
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
    use crate::skills::{
        builtin::{BUILTINS, builtins},
        markdown::{MAX_SKILL, parse},
    };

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
