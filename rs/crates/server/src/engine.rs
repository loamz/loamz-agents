//! The part of the server that runs workflows. It holds no state of its own: what to do next is worked out, every tick, from what the
//! database says (`loamz_agents_workflows::ready`), a step is taken by compare-and-set with a lease so two servers never run one, and
//! whatever happens is written back in a transaction. A server that dies loses nothing: its steps come back when their leases run out.

use std::{sync::Arc, time::Duration};

use futures_util::StreamExt;
use loamz_agents_kernel::{Message, Role, RunEvent, run};
use loamz_agents_stores::Run;
use loamz_agents_workflows::{
    Definition, Kind, Outcome, State, States, Step, blocked, outcome, ready, render,
};

use crate::{
    prepare::{Acting, AgentSpec, Prepared, Scope, prepare},
    state::Shared,
};

/// A step must say it is alive within this long; the server working on it says so well inside it.
const LEASE: Duration = Duration::from_secs(20);
const BEAT: Duration = Duration::from_secs(5);

fn lease_ms() -> i64 {
    i64::try_from(LEASE.as_millis()).unwrap_or(i64::MAX)
}

/// Runs the engine until the process ends, looking every `every`.
pub fn spawn(app: Shared, every: Duration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = step_once(&app).await {
                tracing::error!(error = %e, "the workflow engine could not look at the database");
            }
        }
    })
}

/// One look: put lost steps back, close what is over, and start what may start.
pub async fn step_once(app: &Shared) -> Result<(), loamz_agents_stores::DbError> {
    app.workflows.reclaim_expired().await?;
    deliver(app).await?;
    for run in app.workflows.active_runs().await? {
        let Ok(definition) = serde_json::from_str::<Definition>(&run.definition) else {
            app.workflows.finish_run(&run, "failed").await?;
            continue;
        };
        let rows = app.workflows.steps(&run.id).await?;
        let mut states: States = rows
            .iter()
            .filter_map(|r| State::parse(&r.state).map(|s| (r.step_id.clone(), s)))
            .collect();
        let stuck = blocked(&definition, &states);
        if !stuck.is_empty() {
            app.workflows.skip(&run.id, &stuck).await?;
            for s in &stuck {
                states.insert(s.clone(), State::Skipped);
            }
        }
        if let Some(done) = outcome(&definition, &states) {
            app.workflows
                .finish_run(
                    &run,
                    if done == Outcome::Succeeded {
                        "succeeded"
                    } else {
                        "failed"
                    },
                )
                .await?;
            continue;
        }
        for step in ready(&definition, &states) {
            if app.workflows.claim(&run.id, &step.id, lease_ms()).await? {
                let outputs = rows
                    .iter()
                    .filter(|r| r.state == "succeeded")
                    .map(|r| (r.step_id.clone(), r.output.clone()))
                    .collect();
                tokio::spawn(execute(app.clone(), run.clone(), step.clone(), outputs));
            }
        }
    }
    Ok(())
}

/// Messages for workflows: each starts a run of the workflow it is for, with the message as the input. A message is handled once however
/// many servers look; one whose server was lost comes back.
async fn deliver(app: &Shared) -> Result<(), loamz_agents_stores::DbError> {
    for _ in 0..MAX_PER_TICK {
        let Some(message) = app.bus.claim("workflow", LEASE_MS_FOR_MESSAGES).await? else {
            break;
        };
        let outcome = start_for(app, &message).await;
        match &outcome {
            Ok(()) => app.bus.finish(&message.id, Ok(())).await?,
            Err(why) => {
                tracing::warn!(message = %message.id, reason = %why, "a message for a workflow could not start a run");
                app.bus.finish(&message.id, Err(&why.to_string())).await?;
            }
        }
    }
    Ok(())
}

const MAX_PER_TICK: usize = 20;
const LEASE_MS_FOR_MESSAGES: i64 = 30_000;

async fn start_for(app: &Shared, message: &loamz_agents_stores::Delivery) -> Result<(), Failure> {
    let workflow = app
        .workflows
        .get(&message.workspace, message.to.key())
        .await?
        .ok_or(Failure::WorkflowGone)?;
    if workflow.published_version == 0 {
        return Err(Failure::NotPublished);
    }
    let input: serde_json::Value =
        serde_json::from_str(&message.body).unwrap_or(serde_json::Value::Null);
    // A message a person sent starts a run of theirs; one from Data's events is the workflow owner's run.
    let by = message
        .from
        .strip_prefix("user/")
        .unwrap_or(&workflow.owner);
    crate::workflows::begin(app, &workflow, workflow.published_version, by, &input).await?;
    Ok(())
}

/// Why a step or a message for a workflow could not go on. Its words are what the run's record says.
#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("the workflow is gone")]
    WorkflowGone,
    #[error("the workflow is not published")]
    NotPublished,
    #[error("the workspace has used its {0} token limit")]
    OverBudget(&'static str),
    #[error("the agent of this step does not exist any more")]
    AgentGone,
    #[error("the agent has no version")]
    NoVersion,
    #[error("the model stopped without answering")]
    NoAnswer,
    /// What the model run itself reported.
    #[error("{0}")]
    Model(String),
    #[error("{0}")]
    Prompt(String),
    #[error(transparent)]
    Server(#[from] crate::error::Error),
    #[error(transparent)]
    Store(#[from] loamz_agents_stores::DbError),
}

async fn execute(
    app: Shared,
    run: Run,
    step: Step,
    outputs: std::collections::BTreeMap<String, String>,
) {
    // A server runs only so many steps at once; the rest wait their turn, their lease kept alive.
    let Ok(_slot) = app.slots.clone().acquire_owned().await else {
        return;
    };
    let alive = {
        let (app, run, id) = (app.clone(), run.clone(), step.id.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(BEAT).await;
                if app
                    .workflows
                    .extend(&run.id, &id, lease_ms())
                    .await
                    .is_err()
                {
                    break;
                }
            }
        })
    };
    let result = match &step.kind {
        Kind::Approval { .. } => {
            let waiting = app.workflows.await_approval(&run, &step.id).await;
            alive.abort();
            if let Err(e) = waiting {
                tracing::error!(error = %e, run = %run.id, step = %step.id, "could not record a step that waits");
            }
            return;
        }
        Kind::Agent { agent_id, prompt } => answer(&app, &run, agent_id, prompt, &outputs).await,
    };
    let tokens = result.as_ref().map_or(0, |a| a.tokens);
    alive.abort();
    let done = match &result {
        Ok(a) => {
            app.workflows
                .finish_step(&run, &step.id, Ok(&a.text), tokens)
                .await
        }
        Err(why) => {
            app.workflows
                .finish_step(&run, &step.id, Err(&why.to_string()), 0)
                .await
        }
    };
    if let Err(e) = done {
        tracing::error!(error = %e, run = %run.id, step = %step.id, "could not record how a step ended");
    }
}

/// What an agent said to a step, and what it cost in tokens.
struct Answer {
    text: String,
    tokens: i64,
}

/// An agent answers a step's prompt. In a workflow version an admin approved to read data, it is the agent version pinned then, with its
/// tools reading as the workspace's workflow identity within that agent's catalogs. Otherwise it is the version the agent has now
/// (published, else the newest) and has no tools.
async fn answer(
    app: &Shared,
    run: &Run,
    agent_id: &str,
    prompt: &str,
    outputs: &std::collections::BTreeMap<String, String>,
) -> Result<Answer, Failure> {
    if let Some(window) = app.budgets.exhausted(&run.workspace).await? {
        return Err(Failure::OverBudget(window.label()));
    }
    let input: serde_json::Value =
        serde_json::from_str(&run.input).unwrap_or(serde_json::Value::Null);
    let text = render(prompt, &input, outputs).map_err(|e| Failure::Prompt(e.0))?;
    let agent = app
        .agents
        .get(&run.workspace, agent_id)
        .await?
        .ok_or(Failure::AgentGone)?;
    let pinned = app
        .identities
        .approval(&run.workflow_id, run.version)
        .await?
        .and_then(|pins| pins.get(agent_id).copied());
    let version = pinned.unwrap_or(if agent.published_version > 0 {
        agent.published_version
    } else {
        agent.latest_version
    });
    let v = app
        .agents
        .version(&agent.id, version)
        .await?
        .ok_or(Failure::NoVersion)?;
    // A step has an interpreter of its own, with no folder, closed when the step is answered.
    let session = crate::code::Session::Step(uuid::Uuid::new_v4().to_string());
    let scope = Scope {
        workspace: &run.workspace,
        acting: Acting::Workflow {
            approved: pinned.is_some(),
        },
        session: &session,
        file_run: None,
    };
    let Prepared {
        instructions,
        tools,
    } = prepare(app, AgentSpec::of(v), &scope).await?;
    let history = vec![
        Message::new(Role::System, instructions.unwrap_or_default()),
        Message::new(Role::User, text),
    ];
    let answered = collect(run_model(app, tools, history)).await;
    if let Some(code) = &app.code {
        code.close(&session).await;
    }
    answered
}

async fn collect(
    events: impl futures_util::Stream<Item = RunEvent> + Send,
) -> Result<Answer, Failure> {
    let mut events = Box::pin(events);
    while let Some(event) = events.next().await {
        match event {
            RunEvent::Completed { text, usage, .. } => {
                let tokens = i64::try_from(usage.input_tokens.saturating_add(usage.output_tokens))
                    .unwrap_or(i64::MAX);
                return Ok(Answer { text, tokens });
            }
            RunEvent::Failed { reason } => return Err(Failure::Model(reason)),
            _ => {}
        }
    }
    Err(Failure::NoAnswer)
}

fn run_model(
    app: &Shared,
    tools: Vec<Arc<dyn loamz_agents_kernel::Tool>>,
    history: Vec<Message>,
) -> impl futures_util::Stream<Item = RunEvent> + Send {
    let model: Arc<dyn loamz_agents_kernel::Model> = app.model.clone();
    run(model, tools, history, app.limits)
}
