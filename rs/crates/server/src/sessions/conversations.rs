//! The HTTP side of sessions: conversations with a person, and always-on agents. Start one, list them, read one, change and delete.

use super::views::{SessionDetail, SessionKindView, SessionList, SessionView};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_stores::{ChatFilter, Deletion};
use serde::Deserialize;
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{
    SessionPath,
    access::{Need, reachable},
    always_on::{self, AudienceView},
    service,
};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

const MAX_TITLE: usize = 200;

/// A workspace. The person's own conversations in it are all they see.
#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

/// Which sessions to list.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct KindFilter {
    /// `chat` (the default) or `always_on`.
    kind: Option<SessionKindView>,
    /// Only those with this agent.
    agent_id: Option<String>,
    /// Conversations only: `true` lists those that try out a version of an agent (see `version`), and leaves out all others. Left out,
    /// the others.
    testing: Option<bool>,
}

/// What to start a session with. For a conversation everything is optional; an always-on agent needs an agent and a title.
#[derive(Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewSessionBody {
    /// `chat` (the default) or `always_on`.
    kind: Option<SessionKindView>,
    /// A conversation left without one is titled by what is first said in it. An always-on agent is called by it.
    title: Option<String>,
    /// An agent of the workspace to talk to; left out, the plain assistant.
    agent_id: Option<String>,
    /// For an always-on agent: who may reach it. Left out, its owner and the admins.
    audience: Option<AudienceView>,
    /// A conversation that tries out this version of the agent, instead of following the published one: any version for the agent's
    /// maker, the published one for anyone else. It is listed apart (`testing=true`), and keeps the version until it is changed.
    version: Option<i64>,
}

/// A version is a positive number.
fn check_version(version: Option<i64>) -> Result<()> {
    if version.is_some_and(|v| v < 1) {
        return Err(Error::Invalid("a version is 1 or more".into()));
    }
    Ok(())
}

pub(super) fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/sessions", operation_id = "sessions_create", tag = "sessions", params(WorkspacePath), request_body(content = NewSessionBody, description = "Optional."),
    summary = "Start a conversation, with the plain assistant or with an agent of the workspace; or make an always-on agent.",
    responses(
        (status = 201, description = "The new, empty conversation.", body = SessionView),
        (status = 400, description = "The body is not valid, or the version is not one the person may try out.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person belongs to, or the agent is not visible to them.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    member: Member,
    body: Bytes,
) -> Result<(StatusCode, Json<SessionView>)> {
    let new: NewSessionBody = if body.is_empty() {
        NewSessionBody::default()
    } else {
        parse(&body)?
    };
    let title = new.title.unwrap_or_default();
    if title.chars().count() > MAX_TITLE {
        return Err(Error::Invalid(format!(
            "a title is at most {MAX_TITLE} characters"
        )));
    }
    let agent = new.agent_id.unwrap_or_default();
    check_version(new.version)?;
    if matches!(new.kind, Some(SessionKindView::AlwaysOn)) {
        if new.version.is_some() {
            return Err(Error::Invalid(
                "an always-on agent runs the version an admin approved".into(),
            ));
        }
        let id = always_on::create(&app, &member, &title, &agent, new.audience).await?;
        let made = reachable(&app, &member, &id, Need::Read).await?;
        let view = SessionView::new(made.session, made.always_on.as_ref());
        return Ok((StatusCode::CREATED, Json(view)));
    }
    if new.audience.is_some() {
        return Err(Error::Invalid(
            "only an always-on agent has an audience".into(),
        ));
    }
    let testing = new.version.unwrap_or_default();
    let session = service::create_chat(&app, &member, &agent, &title, testing).await?;
    Ok((StatusCode::CREATED, Json(session.into())))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/sessions", operation_id = "sessions_list", tag = "sessions", params(WorkspacePath, KindFilter),
    summary = "The person's conversations in the workspace, or the always-on agents they may reach.",
    responses((status = 200, description = "The conversations.", body = SessionList), (status = 400, description = "`testing` was asked of always-on agents.", body = Problem, content_type = "application/problem+json"), Unauthorized, (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(
    State(app): State<Shared>,
    member: Member,
    Query(filter): Query<KindFilter>,
) -> Result<Json<SessionList>> {
    let agent = filter.agent_id.as_deref();
    let items = match filter.kind.unwrap_or_default() {
        SessionKindView::Chat => {
            let which = ChatFilter {
                agent,
                testing: filter.testing.unwrap_or_default(),
            };
            let subject = &member.caller.subject;
            let rows = app.sessions.chats(&member.ws, subject, &which).await?;
            rows.into_iter().map(SessionView::from).collect()
        }
        SessionKindView::AlwaysOn => {
            if filter.testing.is_some() {
                return Err(Error::Invalid(
                    "only conversations try out a version".into(),
                ));
            }
            let agents = always_on::visible(&app, &member).await?;
            let wanted = |a: &&loamz_agents_stores::AlwaysOn| agent.is_none_or(|id| a.agent == id);
            agents
                .iter()
                .filter(wanted)
                .map(SessionView::from)
                .collect()
        }
    };
    Ok(Json(SessionList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/sessions/{id}", operation_id = "sessions_get", tag = "sessions", params(SessionPath),
    summary = "A conversation: everything said in it, including what the tools answered, and how it stands.",
    responses((status = 200, description = "The conversation.", body = SessionDetail), Unauthorized, (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<SessionDetail>> {
    let reached = reachable(&app, &member, &id, Need::Read).await?;
    let view = SessionView::new(reached.session, reached.always_on.as_ref());
    let talk = app.sessions.talk(&member.ws, &id).await?;
    Ok(Json(SessionDetail::new(view, talk)))
}

/// What to change; what is left out stays. A conversation has only a title.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct SessionChange {
    /// Not empty, at most 200 characters.
    title: Option<String>,
    /// Always-on agents only.
    audience: Option<AudienceView>,
    /// Always-on agents only: switched off, nothing wakes it and the answer under way stops.
    paused: Option<bool>,
    /// Conversations that try out a version only: the version to try from the next answer on. A call under way finishes on the version it
    /// started with.
    version: Option<i64>,
}

#[utoipa::path(
    patch, path = "/api/v1/workspaces/{ws}/sessions/{id}", operation_id = "sessions_update", tag = "sessions", params(SessionPath), request_body = SessionChange,
    summary = "Rename a conversation, change the version a conversation tries out, or change an always-on agent: its name, audience, and whether it is switched on.",
    description = "An always-on agent is changed by its owner and the admins. When anyone but an admin changes who may reach it, its tools are taken back until an admin allows them again.",
    responses(
        (status = 204, description = "Changed."),
        (status = 400, description = "The title is empty or too long, a conversation was given what only an always-on agent has, or the version is not one the person may try out here.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "It is not the person's to change, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn update(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let change = parse::<SessionChange>(&body)?;
    check_version(change.version)?;
    let title = change.title.as_deref().map(str::trim);
    if title.is_some_and(|t| t.is_empty() || t.chars().count() > MAX_TITLE) {
        return Err(Error::Invalid(format!(
            "a title is 1 to {MAX_TITLE} characters"
        )));
    }
    let changed = service::update(
        &app,
        &member,
        &id,
        title,
        change.audience.map(Into::into),
        change.paused,
        change.version,
    )
    .await?;
    if changed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/sessions/{id}", operation_id = "sessions_delete", tag = "sessions", params(SessionPath),
    summary = "Deletes a conversation or an always-on agent: what was said, its triggers, and the files it made. The tokens it used stay counted.",
    responses(
        (status = 204, description = "Deleted."),
        Unauthorized,
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It is still being answered; it was told to stop. Ask again.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete(
    State(app): State<Shared>,
    member: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    let reached = reachable(&app, &member, &id, Need::Manage).await?;
    let person = &member.caller.subject;
    let deleted = if reached.always_on.is_some() {
        app.sessions
            .delete_always_on(&member.ws, &id, person)
            .await?
    } else {
        app.sessions.delete(&member.ws, person, &id).await?
    };
    match deleted {
        Deletion::Done => {
            crate::code::forget(&app, &member.ws, &id).await?;
            Ok(StatusCode::NO_CONTENT)
        }
        Deletion::NotFound => Err(Error::NotFound),
        Deletion::Busy => Err(Error::Conflict(
            "the conversation is still being answered; it was told to stop, ask again".into(),
        )),
    }
}

pub(super) fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/sessions", list)
        .post("/api/v1/workspaces/{ws}/sessions", create)
        .get("/api/v1/workspaces/{ws}/sessions/{id}", get)
        .patch("/api/v1/workspaces/{ws}/sessions/{id}", update)
        .delete("/api/v1/workspaces/{ws}/sessions/{id}", delete)
}

#[derive(OpenApi)]
#[openapi(paths(create, list, get, update, delete), components(schemas(Problem)))]
pub(super) struct Doc;
