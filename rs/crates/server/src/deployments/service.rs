//! Who may do what with a deployment, and what an admin may approve for one. Knows nothing of HTTP.

use std::collections::BTreeSet;

use loamz_agents_stores::{Access, AgentVersion, Deployment};

use crate::{
    error::{Error, Result},
    member::{Member, Standing},
    state::Shared,
    tools::own_tools,
};

const MAX_NAME: usize = 80;

/// What the caller may do with one deployment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // Each is one permission, shown to a screen as it is.
pub(crate) struct Allowed {
    pub change: bool,  // Rename, switch on and off
    pub approve: bool, // Approve or withdraw its access
    pub limits: bool,
    pub keys: bool,
    pub usage: bool,
    pub delete: bool, // Delete it, or erase one of its customers
}

/// The deployment and what the caller may do with it. Whoever may do nothing with it is told that it does not exist.
pub(crate) async fn reach(
    app: &Shared,
    member: &Member,
    id: &str,
) -> Result<(Deployment, Allowed)> {
    let deployment = app.deployments.get(&member.ws, id).await?;
    let deployment = deployment.ok_or(Error::NotFound)?;
    let allowed = allowed(app, member, &deployment)
        .await?
        .ok_or(Error::NotFound)?;
    Ok((deployment, allowed))
}

pub(crate) async fn allowed(
    app: &Shared,
    member: &Member,
    deployment: &Deployment,
) -> Result<Option<Allowed>> {
    let me = member.caller.subject.as_str();
    let admin = member.standing == Standing::Admin;
    let maker = deployment.made_by == me;
    let agent = app.agents.get(&member.ws, &deployment.agent).await?;
    let agent_owner = agent.is_some_and(|agent| agent.owner == me);
    if !(admin || maker || agent_owner) {
        return Ok(None);
    }
    Ok(Some(Allowed {
        change: admin || maker,
        approve: admin,
        limits: admin,
        keys: admin || maker,
        usage: true,
        delete: admin || maker,
    }))
}

/// A refusal of something the caller can see but may not do.
pub(crate) fn may(allowed: bool, what: &str) -> Result<()> {
    if allowed {
        Ok(())
    } else {
        Err(Error::Invalid(format!("{what} is not yours to do here")))
    }
}

/// Makes a deployment of an agent: its maker or an admin.
pub(crate) async fn create(
    app: &Shared,
    member: &Member,
    agent: &str,
    name: &str,
) -> Result<Deployment> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(Error::Invalid(format!(
            "a name is 1 to {MAX_NAME} characters"
        )));
    }
    let found = app
        .agents
        .get(&member.ws, agent)
        .await?
        .ok_or(Error::NotFound)?;
    let me = &member.caller.subject;
    let visible = found.owner == *me || found.published_version > 0;
    if !visible {
        return Err(Error::NotFound);
    }
    if found.owner != *me && member.standing != Standing::Admin {
        return Err(Error::Invalid(
            "only the agent's maker or an admin deploys it".into(),
        ));
    }
    Ok(app.deployments.create(&member.ws, agent, name, me).await?)
}

/// One tool of a version, as an admin decides on it.
pub(crate) struct ProposedTool {
    pub name: String,
    pub offered: bool,
    pub why: Option<&'static str>,
    pub asks: bool,
}

/// What approving `version` would allow: everything the version has, each tool with whether it can be had and whether it asks first.
pub(crate) async fn propose(
    app: &Shared,
    deployment: &Deployment,
    version: i64,
) -> Result<(AgentVersion, Vec<ProposedTool>)> {
    let found = app.agents.version(&deployment.agent, version).await?;
    let found =
        found.ok_or_else(|| Error::Invalid(format!("the agent has no version {version}")))?;
    let available: BTreeSet<String> = own_tools(app)
        .into_iter()
        .map(|(name, _)| name.to_owned())
        .chain(
            app.connections
                .offered_tools(&deployment.workspace)
                .await?
                .into_iter()
                .map(|(name, _)| name),
        )
        .collect();
    let tools = found
        .tools
        .iter()
        .map(|name| {
            let offered = available.contains(name);
            ProposedTool {
                name: name.clone(),
                offered,
                why: (!offered).then_some("this server or workspace does not offer it now"),
                asks: !super::agent::runs_without_asking(name),
            }
        })
        .collect();
    Ok((found, tools))
}

/// Checks that an access asks for nothing its version does not have.
pub(crate) async fn check_access(
    app: &Shared,
    deployment: &Deployment,
    access: &Access,
) -> Result<()> {
    let version = app
        .agents
        .version(&deployment.agent, access.version)
        .await?;
    let version = version
        .ok_or_else(|| Error::Invalid(format!("the agent has no version {}", access.version)))?;
    let within = |asked: &[String], has: &[String], what: &str| -> Result<()> {
        match asked.iter().find(|name| !has.contains(name)) {
            Some(name) => Err(Error::Invalid(format!(
                "{what} {name} is not in version {}",
                access.version
            ))),
            None => Ok(()),
        }
    };
    within(&access.tools, &version.tools, "the tool")?;
    within(
        &access.no_ask,
        &access.tools,
        "the tool that runs without asking,",
    )?;
    within(&access.knowledge, &version.knowledge, "the collection")?;
    let skills: Vec<String> = version
        .skills
        .iter()
        .map(|skill| skill.name.clone())
        .collect();
    within(&access.skills, &skills, "the skill")?;
    for (connection, parts) in &access.connections {
        let has = version
            .connections
            .get(connection)
            .cloned()
            .unwrap_or_default();
        within(parts, &has, &format!("a part of {connection},"))?;
    }
    Ok(())
}
