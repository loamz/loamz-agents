//! Saving a turn, step by step. One transaction renews the hold on the task, writes the step, takes in what came from outside, decides
//! what is next, and closes the turn when that is nothing: there is no moment between two of these in which something can be lost.

use async_trait::async_trait;
use loamz_agents_kernel::{
    AgentRequest, Closed, Conversation, Message, Next, Saved, SessionStore, Step, Then, Todo,
    Unread,
};
use loamz_agents_runtime::{End, Lane, Owned, State, TaskError};
use sqlx::{Any, AnyConnection, Row, Transaction};

use super::{
    Sessions, requests, turn,
    writer::{Writer, used},
};
use crate::{
    Db, audit, budgets,
    db::Change,
    tasks::{Held, Progress, end, failed, hold, queue},
    workflows,
};

/// Closes the turn, and gives the session its next one when something waits: what is due already, or the next time of a schedule. When
/// nothing does, whoever waits for the session hears of it.
async fn finish_turn(
    db: &Db,
    change: &mut Change,
    held: &Held,
    owned: &Owned,
    how: &End,
) -> Result<State, TaskError> {
    let state = end(db, change, owned, how).await?;
    requests::reply_to_requests(db, change, held, (state, how.reason()))
        .await
        .map_err(failed)?;
    let due: Option<i64> =
        sqlx::query("SELECT MIN(due_ms) AS due FROM wakes WHERE session_id = $1 AND taken_ms = 0")
            .bind(&held.subject)
            .fetch_one(&mut **change)
            .await
            .and_then(|row| row.try_get("due"))
            .map_err(failed)?;
    if due.is_some() {
        let person = (!held.person.is_empty()).then_some((&*held.person, &*held.bound));
        let turn = turn(&held.workspace, &held.subject, held.lane, due, person);
        queue(db, change, &turn).await.map_err(failed)?;
    } else if held.lane == Lane::Background {
        let turn_ended = (state, how.reason());
        workflows::step_session_ended(db, change, &held.subject, turn_ended, held.now_ms)
            .await
            .map_err(failed)?;
    }
    let actor = if held.person.is_empty() {
        "agent"
    } else {
        &held.person
    };
    let action = format!("run.{}", state.as_str());
    audit::record(
        change,
        held.now_ms,
        actor,
        &action,
        &owned.id,
        &held.subject,
    )
    .await
    .map_err(failed)?;
    Ok(state)
}

/// A save's transaction, before or after it took the workspace lock. What reaches another session needs the lock, so that two turns that
/// reach each other at the same moment lock in the same order: each its own task first, then the workspace.
enum SaveTransaction {
    Plain(Transaction<'static, Any>),
    Locked(Change),
}

impl SaveTransaction {
    fn connection(&mut self) -> &mut AnyConnection {
        match self {
            Self::Plain(tx) => tx,
            Self::Locked(change) => change,
        }
    }

    async fn locked(self, workspace: &str) -> Result<Change, sqlx::Error> {
        match self {
            Self::Plain(tx) => Db::lock(tx, workspace).await,
            Self::Locked(change) => Ok(change),
        }
    }

    async fn commit(self) -> Result<(), sqlx::Error> {
        match self {
            Self::Plain(tx) => tx.commit().await,
            Self::Locked(change) => change.commit().await,
        }
    }
}

/// What the tools of this step asked other agents, with the operation that asked.
fn agent_requests_in(step: &Step) -> Vec<(&str, &AgentRequest)> {
    let Step::Answered(answers) = step else {
        return Vec::new();
    };
    let requests = answers.iter().filter_map(|answered| {
        let request = answered.request.as_ref()?;
        Some((answered.operation.as_str(), request))
    });
    requests.collect()
}

impl Sessions {
    async fn dispatch_requests(
        &self,
        tx: Transaction<'static, Any>,
        held: &Held,
        step: &Step,
    ) -> Result<SaveTransaction, TaskError> {
        let agent_requests = agent_requests_in(step);
        let mut transaction = if agent_requests.is_empty() {
            SaveTransaction::Plain(tx)
        } else {
            SaveTransaction::Locked(Db::lock(tx, &held.workspace).await.map_err(failed)?)
        };
        for (operation, request) in agent_requests {
            requests::send_request(&self.db, transaction.connection(), held, operation, request)
                .await
                .map_err(failed)?;
        }
        Ok(transaction)
    }

    async fn commit_next(
        &self,
        mut transaction: SaveTransaction,
        held: &Held,
        owned: &Owned,
        next: Next,
    ) -> Result<Then, TaskError> {
        let workspace = &held.workspace;
        // Only a model call can incur a new charge. Avoid the workspace lock
        // for other actions and for workspaces without a budget.
        let needs_budget_check = matches!(next, Next::Do(Todo::Think(_)))
            && budgets::limited(transaction.connection(), workspace)
                .await
                .map_err(failed)?;
        if !needs_budget_check && let Next::Do(action) = next {
            transaction.commit().await.map_err(failed)?;
            return Ok(Then::Go(action));
        }
        let mut change = transaction.locked(workspace).await.map_err(failed)?;
        let end = match next {
            Next::End(end) => end,
            Next::Do(todo) => {
                // What this call may cost was written into the task above, so it is in what is spent.
                let window = budgets::over(&mut change, workspace, held.now_ms, 0);
                let Some(window) = window.await.map_err(failed)? else {
                    change.commit().await.map_err(failed)?;
                    return Ok(Then::Go(todo));
                };
                End::Failed(window.used_up())
            }
        };
        let state = finish_turn(&self.db, &mut change, held, owned, &end).await?;
        change.commit().await.map_err(failed)?;
        Ok(Then::Over {
            state,
            reason: end.reason().to_owned(),
        })
    }

    async fn begin(
        &self,
        owned: &Owned,
        progress: Progress,
    ) -> Result<(Transaction<'static, Any>, Held), TaskError> {
        let mut tx = self.db.pool().begin().await.map_err(failed)?;
        let held = hold(&self.db, &mut tx, owned, progress).await?;
        Ok((tx, held))
    }
}

#[async_trait]
impl SessionStore for Sessions {
    async fn conversation(&self, session: &str) -> Result<Conversation, TaskError> {
        self.load_conversation(session).await.map_err(failed)
    }

    async fn save(&self, owned: &Owned, step: &Step, reserve: i64) -> Result<Saved, TaskError> {
        let progress = Progress {
            made: *step != Step::Look,
            used: used(step),
            reserve,
        };
        let (tx, held) = self.begin(owned, progress).await?;
        let mut transaction = self.dispatch_requests(tx, &held, step).await?;
        let mut writer = Writer::new(self.db.engine, transaction.connection(), &held, &owned.id)
            .await
            .map_err(failed)?;
        writer.write(step).await.map_err(failed)?;
        if held.stop {
            let position = writer.seq;
            transaction.commit().await.map_err(failed)?;
            return Ok(Saved {
                taken: Vec::new(),
                position,
                then: Then::Stop,
            });
        }
        let (taken, next) = writer.next().await.map_err(failed)?;
        let position = writer.seq;
        let then = self.commit_next(transaction, &held, owned, next).await?;
        Ok(Saved {
            taken,
            position,
            then,
        })
    }

    async fn start(&self, owned: &Owned, operation: &str) -> Result<bool, TaskError> {
        let (mut tx, held) = self.begin(owned, Progress::default()).await?;
        if held.stop {
            return Ok(false);
        }
        let started = sqlx::query("UPDATE operations SET standing = 'started', tries = tries + 1, updated_ms = $1 WHERE id = $2 AND session_id = $3 AND standing IN ('asked', 'approved', 'started')")
            .bind(held.now_ms)
            .bind(operation)
            .bind(&held.subject)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        if started.rows_affected() == 0 {
            return Err(TaskError::Lost);
        }
        tx.commit().await.map_err(failed)?;
        Ok(true)
    }

    async fn close(&self, owned: &Owned, end: &End, said: &str) -> Result<Closed, TaskError> {
        let progress = Progress {
            made: true,
            ..Progress::default()
        };
        let (mut tx, held) = self.begin(owned, progress).await?;
        let mut writer = Writer::new(self.db.engine, &mut tx, &held, &owned.id)
            .await
            .map_err(failed)?;
        writer.give_up_calls().await.map_err(failed)?;
        if !said.is_empty() {
            let message = Message::assistant(said, Vec::new());
            writer.say(message).await.map_err(failed)?;
        }
        writer.unread(Unread::Nothing).await.map_err(failed)?;
        let position = writer.seq;
        let mut change = Db::lock(tx, &held.workspace).await.map_err(failed)?;
        let state = finish_turn(&self.db, &mut change, &held, owned, end).await?;
        change.commit().await.map_err(failed)?;
        Ok(Closed { state, position })
    }
}
