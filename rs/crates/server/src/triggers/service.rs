//! Resolve permissions before listing or changing triggers for either target.

use crate::{
    error::{Error, Result},
    member::Member,
    sessions::{Need, always_on_agent},
    state::Shared,
    workflows::visible,
};
use loamz_agents_kernel::Topic;
use loamz_agents_stores::{NewTrigger, Trigger, TriggerTarget, When};

const MAX_TRIGGERS_PER_TARGET: usize = 20;
const MAX_MESSAGE_CHARS: usize = 2000;

fn topic(name: &str) -> Result<Topic> {
    Topic::new(name).map_err(|e| Error::Invalid(e.0.into()))
}

/// What a trigger of this caller may target. Checking a workflow's owner and an agent's managers here keeps both routes the same.
pub(super) enum Target {
    AlwaysOnAgent(String),
    Workflow(loamz_agents_stores::Workflow),
}

pub(super) async fn resolve_target(
    app: &Shared,
    member: &Member,
    agent: Option<&str>,
    workflow: Option<&str>,
    need: Need,
) -> Result<Target> {
    match (agent, workflow) {
        (Some(agent), None) => {
            let found = always_on_agent(app, member, agent, need).await?;
            Ok(Target::AlwaysOnAgent(found.id))
        }
        (None, Some(workflow)) => {
            let found = visible(app, member, workflow).await?;
            if need == Need::Manage && found.owner != member.caller.subject {
                return Err(Error::Invalid(
                    "only the person who made a workflow changes it".into(),
                ));
            }
            Ok(Target::Workflow(found))
        }
        _ => Err(Error::Invalid(
            "name either always_on_agent_id or workflow_id".into(),
        )),
    }
}

pub(super) async fn triggers_of(
    app: &Shared,
    member: &Member,
    target: &Target,
) -> Result<Vec<Trigger>> {
    Ok(match target {
        Target::AlwaysOnAgent(id) => app.triggers.of_agent(&member.ws, id).await?,
        Target::Workflow(workflow) => app.triggers.of_workflow(&member.ws, &workflow.id).await?,
    })
}

pub(super) async fn create(
    app: &Shared,
    member: &Member,
    agent: Option<&str>,
    workflow: Option<&str>,
    schedule: Option<(&str, &str)>,
    topic_name: Option<&str>,
    message: &str,
) -> Result<Trigger> {
    if message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(Error::Invalid(format!(
            "a message is at most {MAX_MESSAGE_CHARS} characters"
        )));
    }

    let target = resolve_target(app, member, agent, workflow, Need::Manage).await?;
    if triggers_of(app, member, &target).await?.len() >= MAX_TRIGGERS_PER_TARGET {
        return Err(Error::Invalid(format!(
            "at most {MAX_TRIGGERS_PER_TARGET} triggers each"
        )));
    }

    let topic = topic_name.map(topic).transpose()?;
    let when = match (schedule, &topic) {
        (Some((cron, zone)), None) => When::Schedule { cron, zone },
        (None, Some(topic)) => When::Topic(topic),
        _ => return Err(Error::Invalid("give either a schedule or a topic".into())),
    };
    let target = match &target {
        Target::AlwaysOnAgent(id) => TriggerTarget::AlwaysOnAgent(id),
        Target::Workflow(workflow) => TriggerTarget::Workflow(workflow),
    };
    let trigger = NewTrigger {
        workspace: &member.ws,
        target,
        when,
        message,
        by: &member.caller.subject,
    };
    let id = app
        .triggers
        .add(&trigger)
        .await?
        .map_err(|bad| Error::Invalid(bad.0.into()))?;
    app.triggers
        .get(&member.ws, &id)
        .await?
        .ok_or(Error::Internal)
}

pub(super) async fn delete(app: &Shared, member: &Member, id: &str) -> Result<bool> {
    let trigger = app
        .triggers
        .get(&member.ws, id)
        .await?
        .ok_or(Error::NotFound)?;
    resolve_target(
        app,
        member,
        trigger.session.as_deref(),
        trigger.workflow.as_deref(),
        Need::Manage,
    )
    .await?;
    Ok(app
        .triggers
        .remove(&member.ws, id, &member.caller.subject)
        .await?)
}
