//! What an admin approves for a deployment, its limits and keys, what its customers used, and erasing one of them.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_stores::{Access, CustomerErasure, KeyAdded};
use serde::Deserialize;
use utoipa::{IntoParams, OpenApi};

use super::{
    api::{DeploymentPath, parse, view},
    service::{self, may, reach},
    views::{
        AccessProposal, AccessView, DeploymentView, ErasedCustomer, LimitsView, NewKeyView,
        UsageView,
    },
};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

const MAX_DAYS: i64 = 90;
const MAX_USER_BYTES: usize = 128;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct KeyPath {
    ws: String,
    id: String,
    /// The key's id.
    key: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct UserPath {
    ws: String,
    id: String,
    /// The customer's id in the app, as its server sends it in `Loamz-User`.
    user: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct VersionQuery {
    /// The version to approve.
    version: i64,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct DaysQuery {
    /// How many days back, today included: 1 to 90, default 7.
    days: Option<i64>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/deployments/{id}/access", operation_id = "deployments_propose_access", tag = "deployments", params(DeploymentPath, VersionQuery),
    summary = "What approving a version would allow: everything in it, with which tools ask the customer first. Its maker or an admin.",
    responses(
        (status = 200, description = "The proposal.", body = AccessProposal),
        (status = 400, description = "No such version, or the caller may not see this.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn propose(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
    Query(q): Query<VersionQuery>,
) -> Result<Json<AccessProposal>> {
    let (deployment, allowed) = reach(&app, &member, &id).await?;
    may(
        allowed.change || allowed.approve,
        "seeing what this deployment could use",
    )?;
    let (version, tools) = service::propose(&app, &deployment, q.version).await?;
    Ok(Json(AccessProposal {
        version: version.version,
        tools: tools.into_iter().map(Into::into).collect(),
        knowledge: version.knowledge,
        skills: version.skills.into_iter().map(|skill| skill.name).collect(),
        connections: version.connections,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/deployments/{id}/access", operation_id = "deployments_approve", tag = "deployments", params(DeploymentPath), request_body = AccessView,
    summary = "Approve what a deployment may use, and so which version runs. Admins only.",
    description = "Every customer of the app can see everything named here. Answers under way finish on the version they started with; publishing the agent never changes a deployment.",
    responses(
        (status = 200, description = "The deployment now.", body = DeploymentView),
        (status = 400, description = "Something named is not in the version, or the caller is not an admin.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn approve(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Json<DeploymentView>> {
    let access: Access = parse::<AccessView>(&body)?.into();
    let (deployment, allowed) = reach(&app, &member, &id).await?;
    may(allowed.approve, "approving what a deployment may use")?;
    service::check_access(&app, &deployment, &access).await?;
    app.deployments
        .approve(&member.ws, &id, &access, &member.caller.subject)
        .await?;
    view(&app, &member, &id).await
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/deployments/{id}/access", operation_id = "deployments_withdraw", tag = "deployments", params(DeploymentPath),
    summary = "Take back what a deployment may use. It switches off, and what its customers asked stops. Admins only.",
    responses(
        (status = 200, description = "The deployment now.", body = DeploymentView),
        (status = 400, description = "The caller is not an admin.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn withdraw(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<DeploymentView>> {
    let (_, allowed) = reach(&app, &member, &id).await?;
    may(allowed.approve, "withdrawing what a deployment may use")?;
    app.deployments
        .withdraw(&member.ws, &id, &member.caller.subject)
        .await?;
    view(&app, &member, &id).await
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/deployments/{id}/limits", operation_id = "deployments_set_limits", tag = "deployments", params(DeploymentPath), request_body = LimitsView,
    summary = "Set a deployment's own limits; null takes one away. Admins only.",
    responses(
        (status = 200, description = "The deployment now.", body = DeploymentView),
        (status = 400, description = "A limit is not a positive number, or the caller is not an admin.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn limits(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Json<DeploymentView>> {
    let asked: LimitsView = parse(&body)?;
    let limits = asked
        .limits()
        .ok_or_else(|| Error::Invalid("a limit is 1 or more, or null".into()))?;
    let (_, allowed) = reach(&app, &member, &id).await?;
    may(allowed.limits, "setting a deployment's limits")?;
    app.deployments
        .set_limits(&member.ws, &id, limits, &member.caller.subject)
        .await?;
    view(&app, &member, &id).await
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/deployments/{id}/keys", operation_id = "deployments_add_key", tag = "deployments", params(DeploymentPath),
    summary = "Make a key for the app's server: its maker or an admin. The key is in this answer only.",
    responses(
        (status = 201, description = "Made.", body = NewKeyView),
        (status = 400, description = "The caller may not make keys here.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It has two keys already: revoke one first.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn add_key(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<(StatusCode, Json<NewKeyView>)> {
    let (_, allowed) = reach(&app, &member, &id).await?;
    may(allowed.keys, "making keys for this deployment")?;
    match app
        .deployments
        .add_key(&member.ws, &id, &member.caller.subject)
        .await?
    {
        KeyAdded::Added(key) => Ok((StatusCode::CREATED, Json(key.into()))),
        KeyAdded::NotFound => Err(Error::NotFound),
        KeyAdded::Full => Err(Error::Conflict(
            "it has two keys already: revoke one first".into(),
        )),
    }
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/deployments/{id}/keys/{key}", operation_id = "deployments_revoke_key", tag = "deployments", params(KeyPath),
    summary = "Revoke a key: refused from the next request, and streams opened with it end within 15 seconds.",
    responses(
        (status = 204, description = "Revoked."),
        (status = 400, description = "The caller may not revoke keys here.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment or key for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn revoke_key(
    State(app): State<Shared>,
    member: Member,
    Path((_, id, key)): Path<(String, String, String)>,
) -> Result<StatusCode> {
    let (_, allowed) = reach(&app, &member, &id).await?;
    may(allowed.keys, "revoking keys of this deployment")?;
    if app
        .deployments
        .revoke_key(&member.ws, &id, &key, &member.caller.subject)
        .await?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/deployments/{id}/usage", operation_id = "deployments_usage", tag = "deployments", params(DeploymentPath, DaysQuery),
    summary = "What a deployment's customers used. Never what they said.",
    responses((status = 200, description = "The usage.", body = UsageView), (status = 400, description = "`days` is not 1 to 90.", body = Problem, content_type = "application/problem+json"), Unauthorized, (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json"))
)]
async fn usage(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
    Query(q): Query<DaysQuery>,
) -> Result<Json<UsageView>> {
    let days = q.days.unwrap_or(7);
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(Error::Invalid(format!("days is 1 to {MAX_DAYS}")));
    }
    let (_, allowed) = reach(&app, &member, &id).await?;
    may(allowed.usage, "seeing this deployment's usage")?;
    Ok(Json(app.deployments.usage(&id, days).await?.into()))
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/deployments/{id}/users/{user}", operation_id = "deployments_erase_customer", tag = "deployments", params(UserPath),
    summary = "Erase one customer: every conversation they had with this deployment. Its maker or an admin.",
    responses(
        (status = 200, description = "Erased.", body = ErasedCustomer),
        (status = 400, description = "The caller may not erase customers here.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such deployment for the person.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "One of their answers is still being written; it was told to stop. Ask again.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn erase_customer(
    State(app): State<Shared>,
    member: Member,
    Path((_, id, user)): Path<(String, String, String)>,
) -> Result<Json<ErasedCustomer>> {
    if user.is_empty() || user.len() > MAX_USER_BYTES {
        return Err(Error::Invalid(format!(
            "a customer's id is 1 to {MAX_USER_BYTES} bytes"
        )));
    }
    let (_, allowed) = reach(&app, &member, &id).await?;
    may(allowed.delete, "erasing this deployment's customers")?;
    match app
        .deployments
        .erase_customer(&member.ws, &id, &user, &member.caller.subject)
        .await?
    {
        CustomerErasure::Done(conversations) => Ok(Json(ErasedCustomer { conversations })),
        CustomerErasure::Busy => Err(Error::Conflict(
            "one of their answers is still being written; it was told to stop, ask again".into(),
        )),
    }
}

pub(super) fn routes(one: &str) -> Routes {
    Routes::new()
        .get(&format!("{one}/access"), propose)
        .put(&format!("{one}/access"), approve)
        .delete(&format!("{one}/access"), withdraw)
        .put(&format!("{one}/limits"), limits)
        .post(&format!("{one}/keys"), add_key)
        .delete(&format!("{one}/keys/{{key}}"), revoke_key)
        .get(&format!("{one}/usage"), usage)
        .delete(&format!("{one}/users/{{user}}"), erase_customer)
}

#[derive(OpenApi)]
#[openapi(
    paths(
        propose,
        approve,
        withdraw,
        limits,
        add_key,
        revoke_key,
        usage,
        erase_customer
    ),
    components(schemas(Problem))
)]
pub(super) struct Doc;
