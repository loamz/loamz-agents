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
    testing: i64,
) -> Result<SessionRow> {
    match agent::check(app, member, agent, 0).await {
        // Do not disclose whether the caller lacks access or the agent is missing.
        Err(Error::Conflict(_)) => return Err(Error::NotFound),
        checked => checked?,
    }
    if testing > 0 {
        check_testing(app, member, agent, testing).await?;
    }
    let new = NewSession {
        workspace: &member.ws,
        agent,
        key: None,
        kind: SessionKind::Chat,
        owner: &member.caller.subject,
        title,
        version: testing,
    };
    let id = app.sessions.create(&new).await?;
    let made = reachable(app, member, &id, Need::Read).await?;
    Ok(made.session)
}

/// A version the person may try out in a conversation with this agent.
async fn check_testing(app: &Shared, member: &Member, agent_id: &str, version: i64) -> Result<()> {
    if agent_id.is_empty() {
        return Err(Error::Invalid(
            "only a conversation with an agent tries out a version".into(),
        ));
    }
    let agent = app.agents.get(&member.ws, agent_id).await?;
    let agent = agent.ok_or(Error::NotFound)?;
    if agent::may_try(app, &agent, &member.caller.subject, version).await? {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "version {version} cannot be tried out: choose the published version, or any version of an agent you made"
        )))
    }
}

pub(super) async fn update(
    app: &Shared,
    member: &Member,
    id: &str,
    title: Option<&str>,
    audience: Option<Audience>,
    paused: Option<bool>,
    version: Option<i64>,
) -> Result<bool> {
    let reached = reachable(app, member, id, Need::Manage).await?;
    let person = &member.caller.subject;
    let changed = if let Some(agent) = &reached.always_on {
        if version.is_some() {
            return Err(Error::Invalid(
                "an always-on agent runs the version an admin approved".into(),
            ));
        }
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
            return Err(Error::Invalid(
                "a conversation has only a title, and the version it tries out".into(),
            ));
        }
        if let Some(version) = version {
            if reached.session.version == 0 {
                return Err(Error::Invalid(
                    "only a conversation that tries out a version changes it".into(),
                ));
            }
            check_testing(app, member, &reached.session.agent, version).await?;
        }
        let mut changed = true;
        if let Some(version) = version {
            changed &= app
                .sessions
                .try_version(&member.ws, person, id, version)
                .await?;
        }
        if let Some(title) = title {
            changed &= app.sessions.rename(&member.ws, person, id, title).await?;
        }
        changed
    };
    Ok(changed)
}
