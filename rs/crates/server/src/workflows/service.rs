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
async fn check(app: &Shared, m: &Member, definition: &Definition) -> Result<()> {
    validate(definition).map_err(|e| Error::Invalid(e.0))?;
    for step in &definition.steps {
        if let Kind::Agent { agent_id, .. } = &step.kind {
            let agent = app.agents.get(&m.ws, agent_id).await?;
            let visible =
                agent.is_some_and(|a| a.owner == m.caller.subject || a.published_version > 0);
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

pub(crate) async fn visible(app: &Shared, m: &Member, id: &str) -> Result<Workflow> {
    let w = app.workflows.get(&m.ws, id).await?.ok_or(Error::NotFound)?;
    if w.owner == m.caller.subject || w.published_version > 0 {
        Ok(w)
    } else {
        Err(Error::NotFound)
    }
}

fn only_the_owner(w: &Workflow, m: &Member) -> Result<()> {
    if w.owner == m.caller.subject {
        Ok(())
    } else {
        Err(Error::Invalid(
            "only the person who made a workflow changes it".into(),
        ))
    }
}

pub(super) async fn list(app: &Shared, m: &Member) -> Result<Vec<Workflow>> {
    Ok(app.workflows.list(&m.ws, &m.caller.subject).await?)
}

pub(super) async fn create(
    app: &Shared,
    m: &Member,
    name: &str,
    definition: &Definition,
) -> Result<Workflow> {
    if !m.standing.may_build() {
        return Err(Error::Invalid("a viewer cannot make workflows".into()));
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(Error::Invalid("a name is 1 to 80 characters".into()));
    }
    check(app, m, definition).await?;
    let text = serde_json::to_string(definition).map_err(|_| Error::Internal)?;
    app.workflows
        .create(&m.ws, &m.caller.subject, name, &text)
        .await?
        .ok_or_else(|| Error::Conflict(format!("a workflow named {name} exists in this workspace")))
}

/// A workflow and the definition of the version the person is shown: their own newest, or the published one.
pub(super) async fn get(
    app: &Shared,
    m: &Member,
    id: &str,
) -> Result<(Workflow, Option<Definition>)> {
    let w = visible(app, m, id).await?;
    let shown = if w.owner == m.caller.subject {
        w.latest_version
    } else {
        w.published_version
    };
    let definition = match app.workflows.version(&w.id, shown).await? {
        Some(v) => serde_json::from_str(&v.definition).ok(),
        None => None,
    };
    Ok((w, definition))
}

/// Saves a new version and returns its number.
pub(super) async fn save_version(
    app: &Shared,
    m: &Member,
    id: &str,
    definition: &Definition,
) -> Result<i64> {
    let w = visible(app, m, id).await?;
    only_the_owner(&w, m)?;
    check(app, m, definition).await?;
    let text = serde_json::to_string(definition).map_err(|_| Error::Internal)?;
    Ok(app
        .workflows
        .add_version(&w, &text, &m.caller.subject)
        .await?)
}

/// Publishes a version for the workspace, or with 0 takes the workflow back.
pub(super) async fn publish(app: &Shared, m: &Member, id: &str, version: i64) -> Result<()> {
    let w = visible(app, m, id).await?;
    only_the_owner(&w, m)?;
    if version != 0 && app.workflows.version(&w.id, version).await?.is_none() {
        return Err(Error::Invalid(format!(
            "the workflow has no version {version}"
        )));
    }
    Ok(app
        .workflows
        .publish(&w, version, &m.caller.subject)
        .await?)
}

pub(super) async fn delete(app: &Shared, m: &Member, id: &str) -> Result<()> {
    let w = visible(app, m, id).await?;
    only_the_owner(&w, m)?;
    Ok(app.workflows.delete(&w, &m.caller.subject).await?)
}

/// A run, how far its steps are, and what in it waits for the person.
pub(super) type RunDetails = (Run, Vec<StepRow>, Vec<PendingApproval>);

/// Starts a run of the version the person may start: the published one, else the owner's newest. It keeps a copy of the definition.
pub(super) async fn start_run(
    app: &Shared,
    m: &Member,
    id: &str,
    input: &Value,
) -> Result<RunDetails> {
    let w = visible(app, m, id).await?;
    let version = if w.published_version > 0 {
        w.published_version
    } else if w.owner == m.caller.subject {
        w.latest_version
    } else {
        return Err(Error::Conflict("the workflow is not published".into()));
    };
    let version = app.workflows.version(&w.id, version).await?;
    let version = version.ok_or(Error::Internal)?;
    let input = serde_json::to_string(input).map_err(|_| Error::Internal)?;
    let started = app
        .workflows
        .start_run(&w, &version, &m.caller.subject, &input)
        .await?;
    run(app, m, &started).await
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
pub(super) async fn runs(app: &Shared, m: &Member) -> Result<Vec<RunDetails>> {
    let waiting = app.approvals.waiting_for(&m.ws, &m.caller.subject).await?;
    let mut found = Vec::new();
    for run in app.workflows.runs(&m.ws, &m.caller.subject, 50).await? {
        let steps = app.workflows.steps(&run.id).await?;
        let approvals = approvals_in_run(&run, &waiting);
        found.push((run, steps, approvals));
    }
    Ok(found)
}

async fn visible_run(app: &Shared, m: &Member, id: &str) -> Result<Run> {
    let run = app.workflows.run(&m.ws, &m.caller.subject, id).await?;
    run.ok_or(Error::NotFound)
}

/// One of the runs the person may see.
pub(super) async fn run(app: &Shared, m: &Member, id: &str) -> Result<RunDetails> {
    let run = visible_run(app, m, id).await?;
    let steps = app.workflows.steps(&run.id).await?;
    let waiting = app.approvals.waiting_for(&m.ws, &m.caller.subject).await?;
    let approvals = approvals_in_run(&run, &waiting);
    Ok((run, steps, approvals))
}

pub(super) async fn stop(app: &Shared, m: &Member, id: &str) -> Result<()> {
    let run = visible_run(app, m, id).await?;
    if app.workflows.stop(&run, &m.caller.subject).await? {
        Ok(())
    } else {
        Err(Error::Conflict("the run is over already".into()))
    }
}
