//! The HTTP side of deployments, for the workspace's members: make one, see it, rename it, switch it on or off, delete it. What it may use,
//! its keys and its usage are in `settings`. Its customers reach it through AG-UI (`ag_ui`), never here.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_stores::{Deletion, OffReason, SwitchOn};
use serde::Deserialize;
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{
    service::{self, may, reach},
    views::{DeploymentList, DeploymentView},
};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

const BASE: &str = "/api/v1/workspaces/{ws}/deployments";

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
pub(super) struct DeploymentPath {
    ws: String,
    /// The deployment's id.
    id: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct AgentFilter {
    /// Only those of this agent.
    agent_id: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewDeployment {
    agent_id: String,
    /// 1 to 80 characters.
    name: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct DeploymentChange {
    name: Option<String>,
    /// Switch it on (it needs an approved access) or off. Off, its customers are refused and what they asked stops.
    on: Option<bool>,
}

pub(super) fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

pub(super) async fn view(app: &Shared, member: &Member, id: &str) -> Result<Json<DeploymentView>> {
    let (deployment, allowed) = reach(app, member, id).await?;
    let keys = app.deployments.keys(id).await?;
    Ok(Json(DeploymentView::new(deployment, keys, allowed)))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/deployments", operation_id = "deployments_list", tag = "deployments", params(WorkspacePath, AgentFilter),
    summary = "The deployments the caller may see: of their agents, those they made, and all of them for an admin.",
    responses((status = 200, description = "The newest first.", body = DeploymentList), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(
    State(app): State<Shared>,
    member: Member,
    Query(filter): Query<AgentFilter>,
) -> Result<Json<DeploymentList>> {
    let mut items = vec![];
    for deployment in app.deployments.list(&member.ws).await? {
        if filter
            .agent_id
            .as_ref()
            .is_some_and(|agent| *agent != deployment.agent)
        {
            continue;
        }
        if let Some(allowed) = service::allowed(&app, &member, &deployment).await? {
            let keys = app.deployments.keys(&deployment.id).await?;
            items.push(DeploymentView::new(deployment, keys, allowed));
        }
    }
    Ok(Json(DeploymentList { items }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/deployments", operation_id = "deployments_create", tag = "deployments", params(WorkspacePath), request_body = NewDeployment,
    summary = "Deploy an agent: the agent's maker or an admin. It starts switched off, with nothing approved and no keys.",
    responses(
        (status = 201, description = "Made.", body = DeploymentView),
        (status = 400, description = "The body is not valid, or the caller may not deploy this agent.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such agent for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    member: Member,
    body: Bytes,
) -> Result<(StatusCode, Json<DeploymentView>)> {
    let new: NewDeployment = parse(&body)?;
    let made = service::create(&app, &member, &new.agent_id, &new.name).await?;
    Ok((StatusCode::CREATED, view(&app, &member, &made.id).await?))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/deployments/{id}", operation_id = "deployments_get", tag = "deployments", params(DeploymentPath),
    summary = "One deployment.",
    responses((status = 200, description = "The deployment.", body = DeploymentView), Unauthorized, (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<DeploymentView>> {
    view(&app, &member, &id).await
}

#[utoipa::path(
    patch, path = "/api/v1/workspaces/{ws}/deployments/{id}", operation_id = "deployments_update", tag = "deployments", params(DeploymentPath), request_body = DeploymentChange,
    summary = "Rename a deployment, or switch it on or off: its maker or an admin.",
    responses(
        (status = 200, description = "The deployment now.", body = DeploymentView),
        (status = 400, description = "The body is not valid, or the caller may not change it.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It cannot be switched on before an admin approves its access.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn update(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Json<DeploymentView>> {
    let change: DeploymentChange = parse(&body)?;
    let (_, allowed) = reach(&app, &member, &id).await?;
    may(allowed.change, "changing this deployment")?;
    let by = &member.caller.subject;
    if let Some(name) = &change.name {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
            return Err(Error::Invalid("a name is 1 to 80 characters".into()));
        }
        app.deployments.rename(&member.ws, &id, name, by).await?;
    }
    match change.on {
        Some(true) => match app.deployments.switch_on(&member.ws, &id, by).await? {
            SwitchOn::Done => {}
            SwitchOn::NotFound => return Err(Error::NotFound),
            SwitchOn::NeedsAccess => {
                return Err(Error::Conflict(
                    "an admin must approve its access before it is switched on".into(),
                ));
            }
        },
        Some(false) => {
            app.deployments
                .switch_off(&member.ws, &id, OffReason::SwitchedOff, by)
                .await?;
        }
        None => {}
    }
    view(&app, &member, &id).await
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/deployments/{id}", operation_id = "deployments_delete", tag = "deployments", params(DeploymentPath),
    summary = "Delete a deployment, its keys and every conversation of its customers: its maker or an admin. The tokens used stay counted.",
    responses(
        (status = 204, description = "Deleted."),
        (status = 400, description = "The caller may not delete it.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "A customer's answer is still being written; it was told to stop. Ask again.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    let (_, allowed) = reach(&app, &member, &id).await?;
    may(allowed.delete, "deleting this deployment")?;
    match app
        .deployments
        .delete(&member.ws, &id, &member.caller.subject)
        .await?
    {
        Deletion::Done => Ok(StatusCode::NO_CONTENT),
        Deletion::NotFound => Err(Error::NotFound),
        Deletion::Busy => Err(Error::Conflict(
            "a customer's answer is still being written; it was told to stop, ask again".into(),
        )),
    }
}

pub(super) fn routes() -> Routes {
    let one = format!("{BASE}/{{id}}");
    Routes::new()
        .get(BASE, list)
        .post(BASE, create)
        .get(&one, get)
        .patch(&one, update)
        .delete(&one, delete)
        .merge(super::settings::routes(&one))
}

#[derive(OpenApi)]
#[openapi(paths(list, create, get, update, delete), components(schemas(Problem)))]
pub(super) struct Doc;
