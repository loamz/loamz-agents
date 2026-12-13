//! Always-on agents through `/sessions`: what is particular to them. One is made with `kind: always_on`, read and written to by its
//! audience like a conversation, and changed by its owner and the admins. Only an admin lets it use its tools.

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use loamz_agents_stores::{AlwaysOn, AlwaysOnChange, Audience, NewSession, SessionKind};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use super::{
    SessionPath,
    access::{Need, always_on_agent, may_read},
    agent,
    conversations::parse,
};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::{Member, Standing},
    state::Shared,
};

/// Who may write to an always-on agent, read what it says, and ask it something.
#[derive(Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum AudienceView {
    Owner,     // Its owner and the admins
    Workspace, // Every member
}

impl From<Audience> for AudienceView {
    fn from(audience: Audience) -> Self {
        match audience {
            Audience::Owner => Self::Owner,
            Audience::Workspace => Self::Workspace,
        }
    }
}

impl From<AudienceView> for Audience {
    fn from(audience: AudienceView) -> Self {
        match audience {
            AudienceView::Owner => Self::Owner,
            AudienceView::Workspace => Self::Workspace,
        }
    }
}

/// How an always-on agent is set up.
#[derive(Serialize, ToSchema)]
pub(super) struct AlwaysOnView {
    owner: String,
    audience: AudienceView,
    /// Switched off: nothing wakes it, and what would have woken it waits.
    paused: bool,
    /// The agent version an admin let use its tools, as the workspace's identity; left out when none, and then it has only the tools
    /// for its own session and for asking other agents.
    #[serde(skip_serializing_if = "Option::is_none")]
    tools_approved_version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools_approved_by: Option<String>,
}

impl From<&AlwaysOn> for AlwaysOnView {
    fn from(agent: &AlwaysOn) -> Self {
        let approved = agent.approved_version > 0;
        Self {
            owner: agent.owner.clone(),
            audience: agent.audience.into(),
            paused: agent.paused,
            tools_approved_version: approved.then_some(agent.approved_version),
            tools_approved_by: approved.then(|| agent.approved_by.clone()),
        }
    }
}

/// Makes an always-on agent of a published agent (or one of the caller's own). Viewers may not.
pub(super) async fn create(
    app: &Shared,
    m: &Member,
    name: &str,
    agent_id: &str,
    audience: Option<AudienceView>,
) -> Result<String> {
    if !m.standing.may_build() {
        return Err(Error::Invalid(
            "viewers cannot make always-on agents".into(),
        ));
    }
    if agent_id.is_empty() || name.trim().is_empty() {
        return Err(Error::Invalid(
            "an always-on agent needs an agent_id and a title".into(),
        ));
    }
    match agent::check(app, m, agent_id, 0).await {
        // Whether there is such an agent that is not theirs to see is not told.
        Err(Error::Conflict(_)) => return Err(Error::NotFound),
        checked => checked?,
    }
    let new = NewSession {
        workspace: &m.ws,
        agent: agent_id,
        key: None,
        kind: SessionKind::AlwaysOn,
        owner: &m.caller.subject,
        title: name.trim(),
        version: 0,
    };
    let id = app.sessions.create(&new).await?;
    if let Some(audience) = audience {
        let change = AlwaysOnChange {
            audience: Some(audience.into()),
            ..AlwaysOnChange::default()
        };
        app.sessions
            .change_always_on(&m.ws, &id, &change, &m.caller.subject)
            .await?;
    }
    Ok(id)
}

/// The always-on agents the caller may reach.
pub(super) async fn visible(app: &Shared, m: &Member) -> Result<Vec<AlwaysOn>> {
    let all = app.sessions.always_on_agents(&m.ws).await?;
    Ok(all.into_iter().filter(|agent| may_read(agent, m)).collect())
}

/// Which version may use its tools.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ToolAccess {
    /// A version of the agent; from then on that version runs, until this is changed or taken back.
    version: i64,
}

async fn approve(app: &Shared, m: &Member, id: &str, version: i64) -> Result<StatusCode> {
    if m.standing != Standing::Admin {
        return Err(Error::Invalid(
            "only an admin lets an always-on agent use its tools".into(),
        ));
    }
    let agent = always_on_agent(app, m, id, Need::Manage).await?;
    if version > 0 && app.agents.version(&agent.agent, version).await?.is_none() {
        return Err(Error::Invalid(format!(
            "the agent has no version {version}"
        )));
    }
    app.sessions
        .approve_tools(&m.ws, id, version, &m.caller.subject)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/sessions/{id}/tool-access", operation_id = "sessions_approve_tools", tag = "sessions", params(SessionPath), request_body = ToolAccess,
    summary = "Let one version of an always-on agent use its tools, reading as the workspace's workflow identity. Admins only.",
    description = "Without this an always-on agent has only the tools for its own session (wake_me, write_notes) and for asking other agents.",
    responses(
        (status = 204, description = "Approved."),
        (status = 400, description = "The caller is not an admin, or there is no such version.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "There is no such always-on agent for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn approve_tools(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let access: ToolAccess = parse(&body)?;
    if access.version < 1 {
        return Err(Error::Invalid("name a version of the agent".into()));
    }
    approve(&app, &m, &id, access.version).await
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/sessions/{id}/tool-access", operation_id = "sessions_withdraw_tools", tag = "sessions", params(SessionPath),
    summary = "Take an always-on agent's tools away again. Admins only.",
    responses(
        (status = 204, description = "Taken back."),
        (status = 400, description = "The caller is not an admin.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "There is no such always-on agent for the person.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn withdraw_tools(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    approve(&app, &m, &id, 0).await
}

pub(super) fn routes() -> Routes {
    let path = "/api/v1/workspaces/{ws}/sessions/{id}/tool-access";
    Routes::new()
        .put(path, approve_tools)
        .delete(path, withdraw_tools)
}

#[derive(OpenApi)]
#[openapi(paths(approve_tools, withdraw_tools), components(schemas(Problem)))]
pub(super) struct Doc;
