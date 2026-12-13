//! What a person may do with workflows and their runs: who may change, start or stop one, and what a run starts from. Knows nothing of
//! HTTP.

use loamz_agents_stores::{PendingApproval, Run, StepRow, Workflow};
use loamz_agents_workflows::{Definition, Kind, validate};
use serde_json::Value;

use crate::{
    error::{Error, Result},
    member::Member,
    state::Shared,
};

/// A definition that can run, naming only agents the saver can see in this workspace.
async fn check(app: &Shared, member: &Member, definition: &Definition) -> Result<()> {
    validate(definition).map_err(|e| Error::Invalid(e.0))?;
    for step in &definition.steps {
        if let Kind::Agent { agent_id, .. } = &step.kind {
            let agent = app.agents.get(&member.ws, agent_id).await?;
            let visible =
                agent.is_some_and(|a| a.owner == member.caller.subject || a.published_version > 0);
            if !visible {
                return Err(Error::Invalid(format!(
                    "step {} names an agent that is not in this workspace",
                    step.id
                )));
            }
        }
    }
    Ok(())
}

pub(crate) async fn visible(app: &Shared, member: &Member, id: &str) -> Result<Workflow> {
    let workflow = app
        .workflows
        .get(&member.ws, id)
        .await?
        .ok_or(Error::NotFound)?;
    if workflow.owner == member.caller.subject || workflow.published_version > 0 {
        Ok(workflow)
    } else {
        Err(Error::NotFound)
    }
}

pub(super) fn visible_version(workflow: &Workflow, person: &str) -> i64 {
    if workflow.owner == person {
        workflow.latest_version
    } else {
        workflow.published_version
    }
}

fn require_owner(workflow: &Workflow, member: &Member) -> Result<()> {
    if workflow.owner == member.caller.subject {
        Ok(())
    } else {
        Err(Error::Invalid(
            "only the person who made a workflow changes it".into(),
        ))
    }
}

pub(super) async fn list(app: &Shared, member: &Member) -> Result<Vec<Workflow>> {
    Ok(app
        .workflows
        .list(&member.ws, &member.caller.subject)
        .await?)
}

pub(super) async fn create(
    app: &Shared,
    member: &Member,
    name: &str,
    definition: &Definition,
) -> Result<Workflow> {
    if !member.standing.may_build() {
        return Err(Error::Invalid("a viewer cannot make workflows".into()));
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(Error::Invalid("a name is 1 to 80 characters".into()));
    }
    check(app, member, definition).await?;
    let text = serde_json::to_string(definition).map_err(|_| Error::Internal)?;
    app.workflows
        .create(&member.ws, &member.caller.subject, name, &text)
        .await?
        .ok_or_else(|| Error::Conflict(format!("a workflow named {name} exists in this workspace")))
}

/// A workflow and the definition of the version the person is shown: their own newest, or the published one.
pub(super) async fn get(
    app: &Shared,
    member: &Member,
    id: &str,
) -> Result<(Workflow, Option<Definition>)> {
    let workflow = visible(app, member, id).await?;
    let shown = visible_version(&workflow, &member.caller.subject);
    let definition = match app.workflows.version(&workflow.id, shown).await? {
        Some(v) => serde_json::from_str(&v.definition).ok(),
        None => None,
    };
    Ok((workflow, definition))
}

/// Saves a new version and returns its number.
pub(super) async fn save_version(
    app: &Shared,
    member: &Member,
    id: &str,
    definition: &Definition,
) -> Result<i64> {
    let workflow = visible(app, member, id).await?;
    require_owner(&workflow, member)?;
    check(app, member, definition).await?;
    let text = serde_json::to_string(definition).map_err(|_| Error::Internal)?;
    Ok(app
        .workflows
        .add_version(&workflow, &text, &member.caller.subject)
        .await?)
}

/// Publishes a version for the workspace, or with 0 takes the workflow back.
pub(super) async fn publish(app: &Shared, member: &Member, id: &str, version: i64) -> Result<()> {
    let workflow = visible(app, member, id).await?;
    require_owner(&workflow, member)?;
    if version != 0
        && app
            .workflows
            .version(&workflow.id, version)
            .await?
            .is_none()
    {
        return Err(Error::Invalid(format!(
            "the workflow has no version {version}"
        )));
    }
    Ok(app
        .workflows
        .publish(&workflow, version, &member.caller.subject)
        .await?)
}

pub(super) async fn delete(app: &Shared, member: &Member, id: &str) -> Result<()> {
    let workflow = visible(app, member, id).await?;
    require_owner(&workflow, member)?;
    Ok(app
        .workflows
        .delete(&workflow, &member.caller.subject)
        .await?)
}

/// A run, how far its steps are, and what in it waits for the person.
pub(super) type RunDetails = (Run, Vec<StepRow>, Vec<PendingApproval>);

/// Starts a run of the version the person may start: the published one, else the owner's newest. It keeps a copy of the definition.
pub(super) async fn start_run(
    app: &Shared,
    member: &Member,
    id: &str,
    input: &Value,
) -> Result<RunDetails> {
    let workflow = visible(app, member, id).await?;
    let version = if workflow.published_version > 0 {
        workflow.published_version
    } else if workflow.owner == member.caller.subject {
        workflow.latest_version
    } else {
        return Err(Error::Conflict("the workflow is not published".into()));
    };
    let version = app.workflows.version(&workflow.id, version).await?;
    let version = version.ok_or(Error::Internal)?;
    let input = serde_json::to_string(input).map_err(|_| Error::Internal)?;
    let started = app
        .workflows
        .start_run(&workflow, &version, &member.caller.subject, &input)
        .await?;
    run(app, member, &started).await
}

fn approvals_in_run(run: &Run, waiting: &[PendingApproval]) -> Vec<PendingApproval> {
    let here = |approvals: &&PendingApproval| {
        approvals
            .step
            .as_ref()
            .is_some_and(|step| step.run == run.id)
    };
    waiting.iter().filter(here).cloned().collect()
}

/// The person's latest runs.
pub(super) async fn runs(app: &Shared, member: &Member) -> Result<Vec<RunDetails>> {
    let waiting = app
        .approvals
        .waiting_for(&member.ws, &member.caller.subject)
        .await?;
    let mut found = Vec::new();
    for run in app
        .workflows
        .runs(&member.ws, &member.caller.subject, 50)
        .await?
    {
        let steps = app.workflows.steps(&run.id).await?;
        let approvals = approvals_in_run(&run, &waiting);
        found.push((run, steps, approvals));
    }
    Ok(found)
}

async fn visible_run(app: &Shared, member: &Member, id: &str) -> Result<Run> {
    let run = app
        .workflows
        .run(&member.ws, &member.caller.subject, id)
        .await?;
    run.ok_or(Error::NotFound)
}

/// One of the runs the person may see.
pub(super) async fn run(app: &Shared, member: &Member, id: &str) -> Result<RunDetails> {
    let run = visible_run(app, member, id).await?;
    let steps = app.workflows.steps(&run.id).await?;
    let waiting = app
        .approvals
        .waiting_for(&member.ws, &member.caller.subject)
        .await?;
    let approvals = approvals_in_run(&run, &waiting);
    Ok((run, steps, approvals))
}

pub(super) async fn stop(app: &Shared, member: &Member, id: &str) -> Result<()> {
    let run = visible_run(app, member, id).await?;
    if app.workflows.stop(&run, &member.caller.subject).await? {
        Ok(())
    } else {
        Err(Error::Conflict("the run is over already".into()))
    }
}
