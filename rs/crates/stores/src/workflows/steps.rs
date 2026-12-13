//! What a run does next. It is worked out from the graph whenever something of the run has ended, in the transaction that saves the end:
//! nothing looks at runs on a timer, and a server that is lost leaves nothing half done. An agent's step is a session of its own, so it
//! works, waits and recovers as every other agent does.

use std::collections::{BTreeMap, HashMap};

use loamz_agents_kernel::Cause;
use loamz_agents_runtime::{Lane, State as TaskState};
use loamz_agents_workflows::{
    Definition, Kind, Outcome, State, Step, blocked, outcome, ready, render, upstream_steps,
};
use serde_json::Value;
use sqlx::Row;

use super::runs::{self, Run};
use crate::{
    Db, DbError, approvals, audit,
    db::Change,
    sessions::{self, NewSession, SessionKind, Wake},
    tasks::queue,
};

/// How a step ended: what it said, or why it did not.
type StepResult<'a> = Result<&'a str, &'a str>;

/// Starts whatever of the run can start now, and ends the run when nothing is left.
pub(super) async fn advance(db: &Db, tx: &mut Change, run: &str, now: i64) -> Result<(), DbError> {
    let run = runs::load_run(tx, run).await?;
    let definition: Definition = serde_json::from_str(&run.definition)?;
    loop {
        let (mut states, outputs) = load_step_states(tx, &run.id).await?;
        for step in blocked(&definition, &states) {
            set_step_state(tx, &run.id, &step, State::Skipped, now).await?;
            states.insert(step, State::Skipped);
        }
        if let Some(outcome) = outcome(&definition, &states) {
            return finish_run(tx, &run, outcome, now).await;
        }
        let mut a_step_failed = false;
        for step in ready(&definition, &states) {
            a_step_failed |= !start_step(db, tx, &run, &definition, step, &outputs, now).await?;
        }
        if !a_step_failed {
            return Ok(());
        }
    }
}

type StepStates = (HashMap<String, State>, BTreeMap<String, String>);

/// How far each step is, and what the ones that succeeded said.
async fn load_step_states(tx: &mut Change, run: &str) -> Result<StepStates, DbError> {
    let rows = sqlx::query("SELECT step_id, state, output FROM workflow_steps WHERE run_id = $1")
        .bind(run)
        .fetch_all(&mut **tx)
        .await?;
    let (mut states, mut outputs) = (HashMap::new(), BTreeMap::new());
    for row in &rows {
        let step: String = row.try_get("step_id")?;
        let Some(state) = State::parse(&row.try_get::<String, _>("state")?) else {
            continue;
        };
        if state == State::Succeeded {
            outputs.insert(step.clone(), row.try_get("output")?);
        }
        states.insert(step, state);
    }
    Ok((states, outputs))
}

async fn set_step_state(
    tx: &mut Change,
    run: &str,
    step: &str,
    state: State,
    now: i64,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE workflow_steps SET state = $1, updated_ms = $2 WHERE run_id = $3 AND step_id = $4",
    )
    .bind(state.as_str())
    .bind(now)
    .bind(run)
    .bind(step)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Starts a step. `false` when it could not and has failed, which can change what comes next.
async fn start_step(
    db: &Db,
    tx: &mut Change,
    run: &Run,
    definition: &Definition,
    step: &Step,
    outputs: &BTreeMap<String, String>,
    now: i64,
) -> Result<bool, DbError> {
    let upstream = upstream_steps(definition, step);
    let outputs = outputs
        .iter()
        .filter(|(id, _)| upstream.contains(id.as_str()))
        .map(|(id, output)| (id.clone(), output.clone()))
        .collect();
    let input: Value = serde_json::from_str(&run.input)?;
    let text = match render(step.kind.text(), &input, &outputs) {
        Ok(text) => text,
        Err(why) => {
            finish_step(tx, &run.id, &step.id, Err(&why.0), "system", now).await?;
            return Ok(false);
        }
    };
    match &step.kind {
        Kind::Agent { agent_id, .. } => {
            start_agent_step(db, tx, run, &step.id, agent_id, &text, now).await?;
        }
        Kind::Approval { .. } => {
            approvals::request_step_approval(tx, &run.id, &step.id, &text, now).await?;
            set_step_state(tx, &run.id, &step.id, State::AwaitingApproval, now).await?;
            audit::record(tx, now, "system", "workflow.await", &run.id, &step.id).await?;
        }
    }
    Ok(true)
}

/// Gives the prompt to the agent in a session of its own, and the session a turn.
async fn start_agent_step(
    db: &Db,
    tx: &mut Change,
    run: &Run,
    step: &str,
    agent: &str,
    prompt: &str,
    now: i64,
) -> Result<(), DbError> {
    let session = NewSession {
        workspace: &run.workspace,
        agent,
        key: Some(&format!("{}/{step}", run.id)),
        kind: SessionKind::Step,
        owner: &run.started_by,
        title: "",
        version: 0,
    };
    let session = sessions::create(db, tx, &session).await?;
    let message = Wake {
        session: &session,
        origin: "step",
        cause: Cause::Message,
        trigger: "",
        event: "",
        body: prompt,
        files: &[],
        due_ms: None,
    };
    sessions::put(db.engine, tx, &message).await?;
    let turn = sessions::turn(&run.workspace, &session, Lane::Background, None, None);
    queue(db, tx, &turn).await?;
    sqlx::query("UPDATE workflow_steps SET state = 'running', session_id = $1, updated_ms = $2 WHERE run_id = $3 AND step_id = $4")
        .bind(&session)
        .bind(now)
        .bind(&run.id)
        .bind(step)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Saves how a step ended, once. `false` when it was over, as every step of a run that was stopped is.
async fn finish_step(
    tx: &mut Change,
    run: &str,
    step: &str,
    result: StepResult<'_>,
    by: &str,
    now: i64,
) -> Result<bool, DbError> {
    let (state, output, error) = match result {
        Ok(said) => (State::Succeeded, said, ""),
        Err(why) => (State::Failed, "", why),
    };
    let done = sqlx::query("UPDATE workflow_steps SET state = $1, output = $2, error = $3, updated_ms = $4 WHERE run_id = $5 AND step_id = $6 AND state IN ('pending', 'running', 'awaiting_approval')")
        .bind(state.as_str())
        .bind(output)
        .bind(error)
        .bind(now)
        .bind(run)
        .bind(step)
        .execute(&mut **tx)
        .await?;
    if done.rows_affected() == 0 {
        return Ok(false);
    }
    let action = format!("workflow.step.{}", state.as_str());
    audit::record(tx, now, by, &action, run, step).await?;
    Ok(true)
}

async fn finish_run(tx: &mut Change, run: &Run, outcome: Outcome, now: i64) -> Result<(), DbError> {
    let state = match outcome {
        Outcome::Succeeded => "succeeded",
        Outcome::Failed => "failed",
    };
    let done = sqlx::query(
        "UPDATE workflow_runs SET state = $1, finished_ms = $2 WHERE id = $3 AND state = 'running'",
    )
    .bind(state)
    .bind(now)
    .bind(&run.id)
    .execute(&mut **tx)
    .await?;
    if done.rows_affected() > 0 {
        let action = format!("workflow.run.{state}");
        audit::record(tx, now, "system", &action, &run.id, &run.workflow_id).await?;
    }
    Ok(())
}

/// The turn of a session is over and nothing more is due there. If the session answers a step, the run goes on.
pub(crate) async fn step_session_ended(
    db: &Db,
    tx: &mut Change,
    session: &str,
    turn_ended: (TaskState, &str),
    now: i64,
) -> Result<(), DbError> {
    let Some(row) = sqlx::query("SELECT run_id, step_id FROM workflow_steps WHERE session_id = $1")
        .bind(session)
        .fetch_optional(&mut **tx)
        .await?
    else {
        return Ok(());
    };
    let (run, step): (String, String) = (row.try_get("run_id")?, row.try_get("step_id")?);
    let step_over = match turn_ended {
        (TaskState::Waiting, _) => {
            sqlx::query("UPDATE workflow_steps SET state = 'awaiting_approval', updated_ms = $1 WHERE run_id = $2 AND step_id = $3 AND state = 'running'")
                .bind(now)
                .bind(&run)
                .bind(&step)
                .execute(&mut **tx)
                .await?;
            false
        }
        (TaskState::Done, _) => {
            let said = sqlx::query("SELECT body FROM messages WHERE session_id = $1 AND role = 'assistant' ORDER BY seq DESC LIMIT 1")
                .bind(session)
                .fetch_optional(&mut **tx)
                .await?
                .map(|row| row.try_get::<String, _>("body"))
                .transpose()?;
            let result = said.as_deref().ok_or("the agent gave no answer");
            finish_step(tx, &run, &step, result, "system", now).await?
        }
        (_, why) => finish_step(tx, &run, &step, Err(why), "system", now).await?,
    };
    if step_over {
        advance(db, tx, &run, now).await?;
    }
    Ok(())
}

/// An agent's step that waited for a person works again.
pub(crate) async fn resume_step(
    tx: &mut Change,
    run: &str,
    step: &str,
    now: i64,
) -> Result<(), DbError> {
    sqlx::query("UPDATE workflow_steps SET state = 'running', updated_ms = $1 WHERE run_id = $2 AND step_id = $3 AND state = 'awaiting_approval'")
        .bind(now)
        .bind(run)
        .bind(step)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// A person has decided about a step that asks. Its answer is what they said about it.
pub(crate) async fn apply_step_decision(
    db: &Db,
    tx: &mut Change,
    (run, step): (&str, &str),
    (by, yes, comment): (&str, bool, &str),
    now: i64,
) -> Result<(), DbError> {
    sqlx::query("UPDATE workflow_steps SET decided_by = $1 WHERE run_id = $2 AND step_id = $3")
        .bind(by)
        .bind(run)
        .bind(step)
        .execute(&mut **tx)
        .await?;
    let refused = format!("refused: {comment}");
    let result = if yes {
        Ok(comment)
    } else if comment.is_empty() {
        Err("refused")
    } else {
        Err(refused.as_str())
    };
    if finish_step(tx, run, step, result, by, now).await? {
        advance(db, tx, run, now).await?;
    }
    Ok(())
}
