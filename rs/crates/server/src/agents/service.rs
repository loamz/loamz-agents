//! What a person may do with agents: the rules for making, changing, publishing and deleting them. Knows nothing of HTTP.

use loamz_agents_stores::{Agent, AgentVersion, NewVersion, Saved};

use crate::{
    error::{Error, Result},
    member::{Member, Standing},
    platform,
    state::Shared,
    tools::NAMES,
};

const MAX_NAME: usize = 80;
const MAX_INSTRUCTIONS: usize = 20_000;
const MAX_CATALOGS: usize = 50;

/// What a version of an agent says, as it is being saved.
pub(super) struct Draft<'a> {
    pub instructions: &'a str,
    pub tools: &'a [String],
    pub catalogs: &'a [String],
    pub knowledge: &'a [String],
    pub skills: &'a [String],
}

async fn check(app: &Shared, ws: &str, definition: &Draft<'_>) -> Result<()> {
    if definition.instructions.trim().is_empty()
        || definition.instructions.chars().count() > MAX_INSTRUCTIONS
    {
        return Err(Error::Invalid(format!(
            "instructions are 1 to {MAX_INSTRUCTIONS} characters"
        )));
    }
    if definition.tools.len() > 32 {
        return Err(Error::Invalid("select at most 32 tools".into()));
    }
    for tool in definition.tools {
        if crate::web::TOOLS.iter().any(|(name, _)| *name == tool) && !app.web.available(tool) {
            return Err(Error::Invalid("a selected web tool is not enabled".into()));
        }
        let is = |(name, _): &(&str, &str)| *name == tool;
        if platform::data::TOOLS.iter().any(is) && !app.platform.tool_list().iter().any(is) {
            return Err(Error::Invalid(format!(
                "the tool {tool} reads Loamz Data, which this server runs without"
            )));
        }
        if app.code.is_none() && tool == crate::code::NAME {
            return Err(Error::Invalid(
                "this server has no code interpreter configured".into(),
            ));
        }
        if !NAMES.contains(&tool.as_str()) && !app.mcp.tool_exists(ws, tool).await? {
            return Err(Error::Invalid("a selected tool does not exist".into()));
        }
    }
    if !app.platform.has_catalogs() && !definition.catalogs.is_empty() {
        return Err(Error::Invalid(
            "catalogs are Loamz Data's, which this server runs without".into(),
        ));
    }
    if definition.catalogs.len() > MAX_CATALOGS
        || definition
            .catalogs
            .iter()
            .any(|c| c.is_empty() || c.len() > 128 || c.contains(','))
    {
        return Err(Error::Invalid(format!(
            "catalogs are at most {MAX_CATALOGS} ids"
        )));
    }
    if definition.knowledge.len() > 16 {
        return Err(Error::Invalid("select at most 16 collections".into()));
    }
    for id in definition.knowledge {
        if app.knowledge.store.get(ws, id).await?.is_none() {
            return Err(Error::NotFound);
        }
    }
    Ok(())
}

/// The agent when the person may see it: theirs, or published in the workspace.
pub(super) async fn visible(app: &Shared, m: &Member, id: &str) -> Result<Agent> {
    let agent = app.agents.get(&m.ws, id).await?.ok_or(Error::NotFound)?;
    if agent.owner == m.caller.subject || agent.published_version > 0 {
        Ok(agent)
    } else {
        Err(Error::NotFound)
    }
}

fn may_change(agent: &Agent, m: &Member) -> Result<()> {
    if agent.owner == m.caller.subject {
        return Ok(());
    }
    // Seen but not theirs: the answer for someone who can see it is that they may not change it.
    Err(Error::Invalid(
        "only the person who made an agent changes it".into(),
    ))
}

/// The version of an agent that a person is shown as its newest: their own, or what is published.
pub(super) fn shown_version(agent: &Agent, person: &str) -> i64 {
    if agent.owner == person {
        agent.latest_version
    } else {
        agent.published_version
    }
}

/// The workspace's agents the person can see, each with the instructions of the version they are shown.
pub(super) async fn list(app: &Shared, m: &Member) -> Result<Vec<(Agent, Option<String>)>> {
    let mut found = vec![];
    for agent in app.agents.list(&m.ws, &m.caller.subject).await? {
        let shown = shown_version(&agent, &m.caller.subject);
        let instructions = app
            .agents
            .version(&agent.id, shown)
            .await?
            .map(|v| v.instructions);
        found.push((agent, instructions));
    }
    Ok(found)
}

pub(super) async fn create(
    app: &Shared,
    m: &Member,
    name: &str,
    draft: &Draft<'_>,
) -> Result<Agent> {
    if !m.standing.may_build() {
        return Err(Error::Invalid("a viewer cannot make agents".into()));
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(Error::Invalid(format!(
            "a name is 1 to {MAX_NAME} characters"
        )));
    }
    check(app, &m.ws, draft).await?;
    let skills = crate::skills::resolve(&app.skills, &m.ws, draft.skills).await?;
    let first = NewVersion {
        instructions: draft.instructions,
        tools: draft.tools,
        catalogs: draft.catalogs,
        knowledge: draft.knowledge,
        skills: &skills,
    };
    match app
        .agents
        .create(&m.ws, &m.caller.subject, name, &first)
        .await?
    {
        Saved::Done(agent) => Ok(agent),
        Saved::NameTaken => Err(Error::Conflict(format!(
            "an agent named {name} exists in this workspace"
        ))),
    }
}

/// An agent and the versions the person may see: all of them for its owner, else the published one.
pub(super) async fn get(app: &Shared, m: &Member, id: &str) -> Result<(Agent, Vec<AgentVersion>)> {
    let agent = visible(app, m, id).await?;
    let mine = agent.owner == m.caller.subject;
    let versions = app
        .agents
        .versions(&agent.id)
        .await?
        .into_iter()
        .filter(|v| mine || v.version == agent.published_version)
        .collect();
    Ok((agent, versions))
}

/// Saves a new version and returns its number.
pub(super) async fn save_version(
    app: &Shared,
    m: &Member,
    id: &str,
    draft: &Draft<'_>,
) -> Result<i64> {
    let agent = visible(app, m, id).await?;
    may_change(&agent, m)?;
    check(app, &m.ws, draft).await?;
    let skills = crate::skills::resolve(&app.skills, &m.ws, draft.skills).await?;
    let version = NewVersion {
        instructions: draft.instructions,
        tools: draft.tools,
        catalogs: draft.catalogs,
        knowledge: draft.knowledge,
        skills: &skills,
    };
    Ok(app
        .agents
        .add_version(&agent, &version, &m.caller.subject)
        .await?)
}

/// Publishes a version for the workspace, or with 0 takes the agent back.
pub(super) async fn publish(app: &Shared, m: &Member, id: &str, version: i64) -> Result<()> {
    let agent = visible(app, m, id).await?;
    if agent.owner != m.caller.subject && m.standing != Standing::Admin {
        return Err(Error::Invalid(
            "only the person who made an agent, or a workspace admin, publishes it".into(),
        ));
    }
    if version != 0 && app.agents.version(&agent.id, version).await?.is_none() {
        return Err(Error::Invalid(format!(
            "the agent has no version {version}"
        )));
    }
    Ok(app
        .agents
        .publish(&agent, version, &m.caller.subject)
        .await?)
}

pub(super) async fn delete(app: &Shared, m: &Member, id: &str) -> Result<()> {
    let agent = visible(app, m, id).await?;
    if agent.owner != m.caller.subject && m.standing != Standing::Admin {
        return Err(Error::Invalid(
            "only the person who made an agent, or a workspace admin, deletes it".into(),
        ));
    }
    Ok(app.agents.delete(&agent, &m.caller.subject).await?)
}

/// The tools an agent can be given in this workspace: each name and what it does.
pub(super) async fn tools(app: &Shared, ws: &str) -> Result<Vec<(String, String)>> {
    let mut found: Vec<(String, String)> = [(
        "search_knowledge",
        "Finds relevant passages in the agent’s collections.",
    )]
    .into_iter()
    .chain(app.platform.tool_list().iter().copied())
    .chain([(crate::code::NAME, crate::code::DESCRIPTION)])
    .filter(|(name, _)| app.code.is_some() || *name != crate::code::NAME)
    .map(|(name, description)| (name.to_owned(), description.to_owned()))
    .collect();
    found.extend(
        crate::web::TOOLS
            .into_iter()
            .filter(|(name, _)| app.web.available(name))
            .map(|(name, description)| (name.to_owned(), description.to_owned())),
    );
    found.extend(app.mcp.tools(ws).await?);
    Ok(found)
}
