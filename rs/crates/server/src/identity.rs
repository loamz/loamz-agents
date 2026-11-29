//! The identity a workspace's workflows act as. A run goes on after the person who started it has left, so it cannot act for them: an
//! admin gives the workspace a Data service principal's token, and a workflow's agent steps read what that principal was granted (and
//! no more than the catalogs the agent has). The token is checked against Data before it is kept, and is kept only in the vault.
//!
//! Having an identity is not enough: an admin also approves each workflow version that may read as it. Whoever can start an approved
//! workflow (a person, or a message on a topic it listens to) can make its agents read, within the agents' catalogs, what the identity
//! was granted, so grant it little.

use std::collections::BTreeMap;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_workflows::{Definition, Kind};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
    workflows::visible,
};

const MAX_TOKEN: usize = 512;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct VersionPath {
    ws: String,
    /// The workflow's id.
    id: String,
    /// The version of the workflow.
    version: i64,
}

/// An agent as it is pinned by an approval: what an admin should read before approving.
#[derive(Serialize, ToSchema)]
struct PinnedAgent {
    agent_id: String,
    name: String,
    version: i64,
    tools: Vec<String>,
    /// The catalogs it may read, by id.
    catalogs: Vec<String>,
}

#[derive(Serialize, ToSchema)]
struct DataAccessView {
    /// Whether this version of the workflow may read as the workspace's identity.
    approved: bool,
    /// The agents of its steps: the pinned versions once approved, else what approving now would pin.
    agents: Vec<PinnedAgent>,
}

#[derive(Deserialize, ToSchema)]
struct NewIdentity {
    /// The token of a Data service principal of this workspace (`lsp_…`). It is write-only: nothing ever shows it again.
    token: String,
}

#[derive(Serialize, ToSchema)]
struct IdentityView {
    /// Whether the workspace's workflows can read data.
    configured: bool,
}

pub(crate) fn reference(workspace: &str) -> String {
    format!("loamz-agents/workflow/{workspace}#token")
}

/// The workspace's workflow token, if it has one.
pub(crate) async fn token(app: &Shared, workspace: &str) -> Result<Option<String>> {
    let kept: Option<String> = app.identities.get(workspace).await?;
    match kept {
        Some(reference) => Ok(Some(app.mcp.vault()?.get(&reference).await?)),
        None => Ok(None),
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflow-identity", operation_id = "workflow_identity_get", tag = "governance", params(WorkspacePath),
    summary = "Whether the workspace's workflows can read data.",
    responses(
        (status = 200, description = "Whether an identity is set.", body = IdentityView),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn get(State(app): State<Shared>, m: Member) -> Result<Json<IdentityView>> {
    Ok(Json(IdentityView {
        configured: app.identities.get(&m.ws).await?.is_some(),
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/workflow-identity", operation_id = "workflow_identity_set", tag = "governance", params(WorkspacePath), request_body = NewIdentity,
    summary = "Give the workspace's workflows a Data service principal to read as, replacing any earlier. Admins only.",
    responses(
        (status = 200, description = "Set.", body = IdentityView),
        (status = 400, description = "Data does not accept the token for this workspace.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person administers.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The vault or Data is not reachable.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn set(State(app): State<Shared>, m: Member, body: Bytes) -> Result<Json<IdentityView>> {
    if !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    let req: NewIdentity = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    if !req.token.starts_with("lsp_") || req.token.len() > MAX_TOKEN {
        return Err(Error::Invalid(
            "the token is a Data service principal's (lsp_…)".into(),
        ));
    }
    let data = app.data.as_ref().ok_or_else(|| {
        Error::Invalid("a workflow identity is Loamz Data's; this server runs without it".into())
    })?;
    // Data says whether the token is good and is this workspace's: only then is it kept.
    data.get(&req.token, &format!("/api/v1/workspaces/{}", m.ws), &[])
        .await
        .map_err(|_| Error::Invalid("Data does not accept that token for this workspace".into()))?;
    let reference = reference(&m.ws);
    app.mcp.vault()?.write(&reference, &req.token).await?;
    app.identities
        .set(&m.ws, &reference, &m.caller.subject)
        .await?;
    Ok(Json(IdentityView { configured: true }))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/workflow-identity", operation_id = "workflow_identity_clear", tag = "governance", params(WorkspacePath),
    summary = "Take the identity away: workflows read nothing again. Admins only.",
    responses(
        (status = 204, description = "Gone."),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person administers.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn clear(State(app): State<Shared>, m: Member) -> Result<StatusCode> {
    if !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    if let Some(reference) = app.identities.clear(&m.ws, &m.caller.subject).await? {
        app.mcp.vault()?.destroy(&reference).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The agents of the steps of a workflow version, each at the version pinned in `pins`, else the one it has now.
async fn agents_of(
    app: &Shared,
    ws: &str,
    workflow: &str,
    version: i64,
    pins: Option<&BTreeMap<String, i64>>,
) -> Result<Vec<PinnedAgent>> {
    let v = app
        .workflows
        .version(workflow, version)
        .await?
        .ok_or(Error::NotFound)?;
    let definition: Definition =
        serde_json::from_str(&v.definition).map_err(|_| Error::Internal)?;
    let mut found = BTreeMap::new();
    for step in &definition.steps {
        let Kind::Agent { agent_id, .. } = &step.kind else {
            continue;
        };
        if found.contains_key(agent_id) {
            continue;
        }
        let agent = app.agents.get(ws, agent_id).await?.ok_or_else(|| {
            Error::Conflict("an agent of this workflow does not exist any more".into())
        })?;
        let pinned =
            pins.and_then(|p| p.get(agent_id).copied())
                .unwrap_or(if agent.published_version > 0 {
                    agent.published_version
                } else {
                    agent.latest_version
                });
        let at = app
            .agents
            .version(&agent.id, pinned)
            .await?
            .ok_or(Error::Internal)?;
        found.insert(
            agent_id.clone(),
            PinnedAgent {
                agent_id: agent.id,
                name: agent.name,
                version: pinned,
                tools: at.tools,
                catalogs: at.catalogs,
            },
        );
    }
    Ok(found.into_values().collect())
}

async fn data_access(
    app: &Shared,
    m: &Member,
    workflow: &str,
    version: i64,
) -> Result<DataAccessView> {
    let pins = app.identities.approval(workflow, version).await?;
    Ok(DataAccessView {
        approved: pins.is_some(),
        agents: agents_of(app, &m.ws, workflow, version, pins.as_ref()).await?,
    })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access", operation_id = "workflow_data_access_get", tag = "governance", params(VersionPath),
    summary = "Whether a version of a workflow may read data, and with which agents.",
    responses(
        (status = 200, description = "The state.", body = DataAccessView),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "An agent of the workflow is gone.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn access_get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id, version)): Path<(String, String, i64)>,
) -> Result<Json<DataAccessView>> {
    let w = visible(&app, &m, &id).await?;
    Ok(Json(data_access(&app, &m, &w.id, version).await?))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access", operation_id = "workflow_data_access_approve", tag = "governance", params(VersionPath),
    summary = "Let this version of a workflow read as the workspace's identity, pinning its agents as they are now. Admins only.",
    responses(
        (status = 200, description = "Approved.", body = DataAccessView),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The person does not administer the workspace, or it does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "An agent of the workflow is gone.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn access_approve(
    State(app): State<Shared>,
    m: Member,
    Path((_, id, version)): Path<(String, String, i64)>,
) -> Result<Json<DataAccessView>> {
    if !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    let w = visible(&app, &m, &id).await?;
    let pins: BTreeMap<String, i64> = agents_of(&app, &m.ws, &w.id, version, None)
        .await?
        .into_iter()
        .map(|a| (a.agent_id, a.version))
        .collect();
    app.identities
        .approve(&m.ws, &w.id, version, &pins, &m.caller.subject)
        .await?;
    Ok(Json(data_access(&app, &m, &w.id, version).await?))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access", operation_id = "workflow_data_access_revoke", tag = "governance", params(VersionPath),
    summary = "Stop this version of a workflow reading data. Admins only.",
    responses(
        (status = 204, description = "Revoked."),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The person does not administer the workspace, or it does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn access_revoke(
    State(app): State<Shared>,
    m: Member,
    Path((_, id, version)): Path<(String, String, i64)>,
) -> Result<StatusCode> {
    if !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    let w = visible(&app, &m, &id).await?;
    app.identities
        .revoke(&m.ws, &w.id, version, &m.caller.subject)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/workflow-identity", get)
        .put("/api/v1/workspaces/{ws}/workflow-identity", set)
        .delete("/api/v1/workspaces/{ws}/workflow-identity", clear)
        .get(
            "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access",
            access_get,
        )
        .put(
            "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access",
            access_approve,
        )
        .delete(
            "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access",
            access_revoke,
        )
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(get, set, clear, access_get, access_approve, access_revoke),
    components(schemas(Problem))
)]
pub struct Doc;
