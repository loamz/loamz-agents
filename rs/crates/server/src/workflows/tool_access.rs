//! Which versions of a workflow may use the tools of their agents. A run goes on after the person who started it has left, so its tools act
//! with the secrets of the workspace's connections instead of for a person. That is why an admin approves each version first.
//!
//! Whoever can start an approved workflow (a person, or a message on a topic it listens to) can make its agents use those tools, so the
//! secrets of connections should open as little as possible.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::ConnectionParts;
use loamz_agents_workflows::{Definition, Kind};
use serde::Serialize;
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::visible;
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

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
    /// The parts of connections it may use, such as the catalogs of `loamz-data`, by id.
    #[schema(value_type = BTreeMap<String, Vec<String>>)]
    connections: ConnectionParts,
}

#[derive(Serialize, ToSchema)]
struct WorkflowToolAccess {
    /// Whether the agents of this version may use their tools.
    approved: bool,
    /// The agents of its steps: the pinned versions once approved, else what approving now would pin.
    agents: Vec<PinnedAgent>,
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
                connections: at.connections,
            },
        );
    }
    Ok(found.into_values().collect())
}

async fn tool_access(
    app: &Shared,
    m: &Member,
    workflow: &str,
    version: i64,
) -> Result<WorkflowToolAccess> {
    let pins = app.tool_approvals.approval(workflow, version).await?;
    Ok(WorkflowToolAccess {
        approved: pins.is_some(),
        agents: agents_of(app, &m.ws, workflow, version, pins.as_ref()).await?,
    })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/tool-access", operation_id = "workflow_tool_get", tag = "governance", params(VersionPath),
    summary = "Whether the agents of a workflow version may use their tools, and which agents those are.",
    responses(
        (status = 200, description = "The state.", body = WorkflowToolAccess),
        Unauthorized,
        (status = 404, description = "It is not visible to the person, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "An agent of the workflow is gone.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id, version)): Path<(String, String, i64)>,
) -> Result<Json<WorkflowToolAccess>> {
    let w = visible(&app, &m, &id).await?;
    Ok(Json(tool_access(&app, &m, &w.id, version).await?))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/tool-access", operation_id = "workflow_tool_approve", tag = "governance", params(VersionPath),
    summary = "Let the agents of this workflow version use their tools, pinning the agents as they are now. Admins only.",
    responses(
        (status = 200, description = "Approved.", body = WorkflowToolAccess),
        Unauthorized,
        (status = 404, description = "The person does not administer the workspace, or it does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "An agent of the workflow is gone.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn approve(
    State(app): State<Shared>,
    m: Member,
    Path((_, id, version)): Path<(String, String, i64)>,
) -> Result<Json<WorkflowToolAccess>> {
    if !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    let w = visible(&app, &m, &id).await?;
    let pins: BTreeMap<String, i64> = agents_of(&app, &m.ws, &w.id, version, None)
        .await?
        .into_iter()
        .map(|a| (a.agent_id, a.version))
        .collect();
    app.tool_approvals
        .approve(&m.ws, &w.id, version, &pins, &m.caller.subject)
        .await?;
    Ok(Json(tool_access(&app, &m, &w.id, version).await?))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/tool-access", operation_id = "workflow_tool_access_withdraw", tag = "governance", params(VersionPath),
    summary = "Take the tools of this workflow version away again. Admins only.",
    responses(
        (status = 204, description = "Withdrawn."),
        Unauthorized,
        (status = 404, description = "The person does not administer the workspace, or it does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn withdraw(
    State(app): State<Shared>,
    m: Member,
    Path((_, id, version)): Path<(String, String, i64)>,
) -> Result<StatusCode> {
    if !m.standing.may_audit() {
        return Err(Error::NotFound);
    }
    let w = visible(&app, &m, &id).await?;
    app.tool_approvals
        .withdraw(&m.ws, &w.id, version, &m.caller.subject)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    let path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/tool-access";
    Routes::new()
        .get(path, get)
        .put(path, approve)
        .delete(path, withdraw)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(get, approve, withdraw), components(schemas(Problem)))]
pub struct Doc;
