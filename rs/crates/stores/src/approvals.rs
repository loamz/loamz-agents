//! What a person has to decide: whether an agent may do something, whether to do again what may have happened already, or whether a
//! workflow goes on. All are asked in one place and decided in one place. Deciding changes exactly what was asked about and lets the
//! work go on, in one transaction.

use loamz_agents_kernel::{Operation, Standing};
use serde_json::Value;
use sqlx::{AnyConnection, AssertSqlSafe, Row, any::AnyRow};

use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
    db::Change,
    sessions::{SessionKind, turn},
    tasks::queue,
    workflows,
};

/// A question that waits for an answer.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingApproval {
    pub id: String,
    pub question: String,
    pub created_ms: i64,
    /// The call it is about; nothing when the workflow itself asks.
    pub call: Option<RequestedCall>,
    /// The step that waits for it; nothing in a conversation.
    pub step: Option<WaitingStep>,
}

/// A call of a tool that an agent wants to make.
#[derive(Clone, Debug, PartialEq)]
pub struct RequestedCall {
    pub session: String,
    pub agent: String,
    pub tool: String,
    pub arguments: Value,
}

/// A step of a run that cannot go on without an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingStep {
    pub run: String,
    pub workflow: String,
    pub step: String,
    pub started_by: String,
}

/// What a person says to a question.
#[derive(Clone, Copy, Debug)]
pub struct ApprovalDecision<'a> {
    pub by: &'a str,
    pub yes: bool,
    /// Kept as the answer of a workflow's own question.
    pub comment: &'a str,
    /// The server that has their sign-in, for a conversation that goes on with it.
    pub server: &'a str,
}

/// Where a question stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answered {
    Waiting,
    Approved,
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionResult {
    Recorded,
    /// Somebody decided before, or the work was stopped.
    AlreadyDecided,
    /// There is none, or it is not this person's to decide.
    NotFound,
}

const SOURCES: &str = "FROM approvals a LEFT JOIN operations o ON o.id = a.operation_id LEFT JOIN sessions s ON s.id = o.session_id \
     LEFT JOIN workflow_runs r ON r.id = a.run_id LEFT JOIN workflows w ON w.id = r.workflow_id";

const COLUMNS: &str = "a.id, a.question, a.created_ms, a.step_id, COALESCE(a.run_id, '') AS run_id, COALESCE(r.workflow_name, '') AS workflow_name, \
     COALESCE(r.started_by, '') AS started_by, COALESCE(o.session_id, '') AS session_id, COALESCE(o.tool, '') AS tool, \
     COALESCE(o.arguments, 'null') AS arguments, COALESCE(s.agent, '') AS agent";

/// What `$2` may decide: in a conversation or always-on agent of theirs, in a run they started, and in a run of a workflow they made.
const DECIDABLE_BY_PERSON: &str = "(((s.kind = 'chat' OR s.kind = 'always_on' OR s.kind = 'app') AND s.owner = $2) OR r.started_by = $2 OR w.owner = $2)";

fn pending_approval(row: &AnyRow) -> Result<PendingApproval, DbError> {
    let (session, run): (String, String) = (row.try_get("session_id")?, row.try_get("run_id")?);
    Ok(PendingApproval {
        id: row.try_get("id")?,
        question: row.try_get("question")?,
        created_ms: row.try_get("created_ms")?,
        call: if session.is_empty() {
            None
        } else {
            Some(RequestedCall {
                session,
                agent: row.try_get("agent")?,
                tool: row.try_get("tool")?,
                arguments: serde_json::from_str(&row.try_get::<String, _>("arguments")?)?,
            })
        },
        step: if run.is_empty() {
            None
        } else {
            Some(WaitingStep {
                run,
                workflow: row.try_get("workflow_name")?,
                step: row.try_get("step_id")?,
                started_by: row.try_get("started_by")?,
            })
        },
    })
}

/// Asks about a call that now stands as one that waits. In a workflow, the run and the step that wait for it are known by the session.
pub(crate) async fn request_call_approval(
    tx: &mut AnyConnection,
    workspace: &str,
    session: &str,
    operation: &Operation,
    now: i64,
) -> Result<(), DbError> {
    let tool = &operation.call.name;
    let question = if operation.standing == Standing::Unsure {
        format!("It is not known whether {tool} happened. Run it again?")
    } else {
        format!("Run {tool}?")
    };
    sqlx::query("INSERT INTO approvals (id, workspace, operation_id, run_id, step_id, question, state, decided_by, created_ms, decided_ms) \
         VALUES ($1, $2, $3, (SELECT run_id FROM workflow_steps WHERE session_id = $4), COALESCE((SELECT step_id FROM workflow_steps WHERE session_id = $4), ''), $5, 'waiting', '', $6, 0)")
        .bind(new_id())
        .bind(workspace)
        .bind(&operation.id)
        .bind(session)
        .bind(question)
        .bind(now)
        .execute(tx)
        .await?;
    Ok(())
}

/// Asks whether a run may go on behind this step.
pub(crate) async fn request_step_approval(
    tx: &mut Change,
    run: &str,
    step: &str,
    question: &str,
    now: i64,
) -> Result<(), DbError> {
    sqlx::query("INSERT INTO approvals (id, workspace, run_id, step_id, question, state, decided_by, created_ms, decided_ms) VALUES ($1, $2, $3, $4, $5, 'waiting', '', $6, 0)")
        .bind(new_id())
        .bind(tx.workspace().to_owned())
        .bind(run)
        .bind(step)
        .bind(question)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(Clone)]
pub struct Approvals {
    db: Db,
}

impl PendingApproval {
    fn audit_subject(&self) -> String {
        match (&self.call, &self.step) {
            (Some(call), _) => format!("agent {}, session {}", call.agent, call.session),
            (None, Some(step)) => format!("run {}, step {}", step.run, step.step),
            (None, None) => String::new(),
        }
    }
}

impl Approvals {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn list(
        &self,
        workspace: &str,
        which: &str,
        value: &str,
    ) -> Result<Vec<PendingApproval>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} {SOURCES} WHERE a.workspace = $1 AND a.state = 'waiting' AND {which} ORDER BY a.created_ms, a.id"
        )))
        .bind(workspace)
        .bind(value)
        .fetch_all(self.db.pool())
        .await?
        .iter()
        .map(pending_approval)
        .collect()
    }

    /// Every question that waits for this person, the oldest first.
    pub async fn waiting_for(
        &self,
        workspace: &str,
        person: &str,
    ) -> Result<Vec<PendingApproval>, DbError> {
        self.list(workspace, DECIDABLE_BY_PERSON, person).await
    }

    /// Every question that waits in a session, the oldest first.
    pub async fn waiting_in(
        &self,
        workspace: &str,
        session: &str,
    ) -> Result<Vec<PendingApproval>, DbError> {
        self.list(workspace, "o.session_id = $2", session).await
    }

    /// Where a question of this person's stands, and the session it is asked in; nothing when it is not theirs.
    pub async fn answered(
        &self,
        workspace: &str,
        person: &str,
        id: &str,
    ) -> Result<Option<(Answered, String)>, DbError> {
        let row = sqlx::query(AssertSqlSafe(format!(
            "SELECT a.state, COALESCE(o.session_id, '') AS session_id {SOURCES} WHERE a.workspace = $1 AND {DECIDABLE_BY_PERSON} AND a.id = $3"
        )))
        .bind(workspace)
        .bind(person)
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let answered = match row.try_get::<String, _>("state")?.as_str() {
            "waiting" => Answered::Waiting,
            "approved" => Answered::Approved,
            _ => Answered::Refused,
        };
        Ok(Some((answered, row.try_get("session_id")?)))
    }

    /// A question that this person may decide or could have decided.
    pub async fn find(
        &self,
        workspace: &str,
        person: &str,
        id: &str,
    ) -> Result<Option<PendingApproval>, DbError> {
        sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS} {SOURCES} WHERE a.workspace = $1 AND {DECIDABLE_BY_PERSON} AND a.id = $3"
        )))
        .bind(workspace)
        .bind(person)
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?
        .as_ref()
        .map(pending_approval)
        .transpose()
    }

    /// Decides, once, if it is this person's to decide.
    pub async fn decide(
        &self,
        workspace: &str,
        id: &str,
        decision: &ApprovalDecision<'_>,
    ) -> Result<DecisionResult, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let row = sqlx::query(AssertSqlSafe(format!(
            "SELECT {COLUMNS}, a.state, COALESCE(a.operation_id, '') AS operation_id, COALESCE(s.kind, '') AS kind {SOURCES} \
             WHERE a.workspace = $1 AND {DECIDABLE_BY_PERSON} AND a.id = $3"
        )))
        .bind(workspace)
        .bind(decision.by)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Ok(DecisionResult::NotFound);
        };
        if row.try_get::<String, _>("state")? != "waiting" {
            return Ok(DecisionResult::AlreadyDecided);
        }
        let standing = if decision.yes {
            Standing::Approved
        } else {
            Standing::Refused
        };
        let now = now_ms();
        sqlx::query(
            "UPDATE approvals SET state = $1, decided_by = $2, decided_ms = $3 WHERE id = $4",
        )
        .bind(standing.as_str())
        .bind(decision.by)
        .bind(now)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let approval = pending_approval(&row)?;
        if let Some(call) = &approval.call {
            let kind = SessionKind::parse(&row.try_get::<String, _>("kind")?);
            let operation: String = row.try_get("operation_id")?;
            self.resume_session(&mut tx, call, kind, (&operation, standing), decision, now)
                .await?;
            if let Some(step) = &approval.step {
                workflows::resume_step(&mut tx, &step.run, &step.step, now).await?;
            }
        } else if let Some(step) = &approval.step {
            let said = (decision.by, decision.yes, decision.comment);
            workflows::apply_step_decision(&self.db, &mut tx, (&step.run, &step.step), said, now)
                .await?;
        }
        let action = format!("approval.{}", standing.as_str());
        let about = approval.audit_subject();
        audit::record(&mut tx, now, decision.by, &action, id, &about).await?;
        tx.commit().await?;
        Ok(DecisionResult::Recorded)
    }

    /// Changes the call itself, exactly the one that was asked about, and gives its session a turn.
    async fn resume_session(
        &self,
        tx: &mut Change,
        call: &RequestedCall,
        kind: SessionKind,
        (operation, standing): (&str, Standing),
        decision: &ApprovalDecision<'_>,
        now: i64,
    ) -> Result<(), DbError> {
        sqlx::query("UPDATE operations SET standing = $1, updated_ms = $2 WHERE id = $3 AND standing IN ('approval', 'unsure')")
            .bind(standing.as_str())
            .bind(now)
            .bind(operation)
            .execute(&mut **tx)
            .await?;
        let person = kind
            .follows_its_owner()
            .then_some((decision.by, decision.server));
        let workspace = tx.workspace().to_owned();
        let turn = turn(&workspace, &call.session, kind.lane(), None, person);
        queue(&self.db, tx, &turn).await?;
        Ok(())
    }
}
