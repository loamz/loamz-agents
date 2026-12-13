//! Changes to personal and always-on sessions share the same access checks.

use super::{
    access::{Need, reachable},
    agent,
};
use crate::{
    error::{Error, Result},
    member::{Member, Standing},
    state::Shared,
};
use loamz_agents_stores::{AlwaysOnChange, Audience, NewSession, SessionKind, SessionRow};

pub(super) async fn create_chat(
    app: &Shared,
    member: &Member,
    agent: &str,
    title: &str,
) -> Result<SessionRow> {
    match agent::check(app, member, agent).await {
        // Do not disclose whether the caller lacks access or the agent is missing.
        Err(Error::Conflict(_)) => return Err(Error::NotFound),
        checked => checked?,
    }
    let new = NewSession {
        workspace: &member.ws,
        agent,
        key: None,
        kind: SessionKind::Chat,
        owner: &member.caller.subject,
        title,
    };
    let id = app.sessions.create(&new).await?;
    let made = reachable(app, member, &id, Need::Read).await?;
    Ok(made.session)
}

pub(super) async fn update(
    app: &Shared,
    member: &Member,
    id: &str,
    title: Option<&str>,
    audience: Option<Audience>,
    paused: Option<bool>,
) -> Result<bool> {
    let reached = reachable(app, member, id, Need::Manage).await?;
    let person = &member.caller.subject;
    let changed = if let Some(agent) = &reached.always_on {
        // Tool approval covers the previous audience. A non-admin cannot extend it.
        let audience_changes = audience.is_some_and(|new| new != agent.audience);
        if audience_changes && agent.approved_version > 0 && member.standing != Standing::Admin {
            app.sessions
                .approve_tools(&member.ws, id, 0, person)
                .await?;
        }
        let settings = AlwaysOnChange {
            title,
            audience,
            paused,
        };
        app.sessions
            .change_always_on(&member.ws, id, &settings, person)
            .await?
    } else {
        if audience.is_some() || paused.is_some() {
            return Err(Error::Invalid("a conversation has only a title".into()));
        }
        let Some(title) = title else {
            return Ok(true);
        };
        app.sessions.rename(&member.ws, person, id, title).await?
    };
    Ok(changed)
}
