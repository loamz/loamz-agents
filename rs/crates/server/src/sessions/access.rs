//! Who may see and change a session. A conversation is its person's alone. An always-on agent is read and written to by its audience,
//! and changed by its owner and the admins.

use loamz_agents_stores::{AlwaysOn, Audience, SessionKind, SessionRow};

use crate::{
    error::{Error, Result},
    member::{Member, Standing},
    state::Shared,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    Read,   // See it, write to it, stop its answer
    Manage, // Change its settings, triggers and tools, delete it
}

/// A session the caller may reach, with an always-on agent's settings.
pub(crate) struct Reachable {
    pub session: SessionRow,
    pub always_on: Option<AlwaysOn>,
}

pub(crate) fn may_read(agent: &AlwaysOn, m: &Member) -> bool {
    agent.audience == Audience::Workspace || may_manage(agent, m)
}

fn may_manage(agent: &AlwaysOn, m: &Member) -> bool {
    agent.owner == m.caller.subject || m.standing == Standing::Admin
}

/// The session, if the caller may do what they need with it. Whether one exists that is not theirs is not told.
pub(crate) async fn reachable(app: &Shared, m: &Member, id: &str, need: Need) -> Result<Reachable> {
    if let Some(session) = app.sessions.chat(&m.ws, &m.caller.subject, id).await? {
        return Ok(Reachable {
            session,
            always_on: None,
        });
    }
    let agent = always_on_agent(app, m, id, need).await?;
    let session = SessionRow {
        id: agent.id.clone(),
        agent: agent.agent.clone(),
        key: String::new(),
        kind: SessionKind::AlwaysOn,
        owner: agent.owner.clone(),
        title: agent.title.clone(),
        created_ms: agent.created_ms,
        updated_ms: agent.updated_ms,
    };
    Ok(Reachable {
        session,
        always_on: Some(agent),
    })
}

/// An always-on agent, if the caller may do what they need with it.
pub(crate) async fn always_on_agent(
    app: &Shared,
    m: &Member,
    id: &str,
    need: Need,
) -> Result<AlwaysOn> {
    let agent = app.sessions.always_on_agent(&m.ws, id).await?;
    let allowed = |agent: &AlwaysOn| match need {
        Need::Read => may_read(agent, m),
        Need::Manage => may_manage(agent, m),
    };
    agent.filter(allowed).ok_or(Error::NotFound)
}
