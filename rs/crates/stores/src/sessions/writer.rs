//! Writing a step of a turn, inside the transaction that holds it.

use loamz_agents_kernel::{
    Answered, Cause, Entry, ExecState, Message, Next, Operation, Recovery, Standing, Step, Todo,
    Unread, Usage, next,
};
use sqlx::{AnyConnection, Row};

use super::{
    append_message, pending_operations,
    wakes::{self, Wake},
};
use crate::{DbError, approvals, budgets, clock::new_id, db::Engine, tasks::Held};

const fn number(unread: Unread) -> i64 {
    match unread {
        Unread::Nothing => 0,
        Unread::Answers => 1,
        Unread::News => 2,
    }
}

const fn unread(number: i64) -> Unread {
    match number {
        0 => Unread::Nothing,
        1 => Unread::Answers,
        _ => Unread::News,
    }
}

fn big(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

pub(super) fn used(step: &Step) -> Usage {
    match step {
        Step::Said { usage, .. } | Step::Summary { usage, .. } => *usage,
        Step::Look | Step::Answered(_) | Step::Ask(_) => Usage::default(),
    }
}

/// A turn that is held, inside the transaction that saves something of it.
pub(super) struct Writer<'a> {
    engine: Engine,
    tx: &'a mut AnyConnection,
    held: &'a Held,
    task: &'a str,
    /// The place of the newest thing in the conversation.
    pub seq: i64,
}

impl<'a> Writer<'a> {
    pub async fn new(
        engine: Engine,
        tx: &'a mut AnyConnection,
        held: &'a Held,
        task: &'a str,
    ) -> Result<Self, DbError> {
        let seq =
            sqlx::query("SELECT COALESCE(MAX(seq), 0) AS n FROM messages WHERE session_id = $1")
                .bind(&held.subject)
                .fetch_one(&mut *tx)
                .await?
                .try_get("n")?;
        Ok(Self {
            engine,
            tx,
            held,
            task,
            seq,
        })
    }

    pub async fn say(&mut self, message: Message) -> Result<(), DbError> {
        self.seq += 1;
        let entry = Entry {
            id: new_id(),
            seq: self.seq,
            cause: Cause::Agent,
            at_ms: self.held.now_ms,
            message,
            files: Vec::new(),
        };
        append_message(self.tx, &self.held.subject, self.task, &entry).await
    }

    pub async fn unread(&mut self, unread: Unread) -> Result<(), DbError> {
        sqlx::query("UPDATE sessions SET unread = $1, updated_ms = $2 WHERE id = $3")
            .bind(number(unread))
            .bind(self.held.now_ms)
            .bind(&self.held.subject)
            .execute(&mut *self.tx)
            .await?;
        Ok(())
    }

    pub async fn write(&mut self, step: &Step) -> Result<(), DbError> {
        let session = &self.held.subject;
        match step {
            Step::Look => {}
            Step::Said {
                text,
                operations,
                original,
                usage,
                pinned,
            } => {
                let calls = operations
                    .iter()
                    .map(|operation| operation.call.clone())
                    .collect();
                let mut message = Message::assistant(text.clone(), calls);
                message.original.clone_from(original);
                self.say(message).await?;
                for (place, operation) in (0..).zip(operations) {
                    self.operation(place, operation).await?;
                }
                self.unread(Unread::Nothing).await?;
                sqlx::query("UPDATE sessions SET pinned = $1, measured = $2, measured_to = $3 WHERE id = $4")
                    .bind(pinned)
                    .bind(big(usage.input_tokens + usage.output_tokens))
                    .bind(self.seq)
                    .bind(session)
                    .execute(&mut *self.tx)
                    .await?;
            }
            Step::Answered(answers) => {
                for answered in answers {
                    self.answer(answered).await?;
                }
                // Something from outside that the model has not seen stays the stronger reason to think.
                sqlx::query("UPDATE sessions SET unread = 1 WHERE id = $1 AND unread = 0")
                    .bind(session)
                    .execute(&mut *self.tx)
                    .await?;
            }
            Step::Ask(operation) => self.request_approval(operation).await?,
            Step::Summary { text, upto, .. } => self.save_summary(text, *upto).await?,
        }
        let used = used(step);
        if used != Usage::default() {
            budgets::count(self.tx, &self.held.workspace, self.held.now_ms, used).await?;
            crate::deployments::count(self.tx, &self.held.subject, self.held.now_ms, used).await?;
        }
        Ok(())
    }

    async fn request_approval(&mut self, operation: &Operation) -> Result<(), DbError> {
        sqlx::query("UPDATE operations SET standing = $1, recovery = $2, tool_hash = $3, updated_ms = $4 WHERE id = $5")
                    .bind(operation.standing.as_str())
                    .bind(operation.recovery.as_str())
                    .bind(&operation.tool_hash)
                    .bind(self.held.now_ms)
                    .bind(&operation.id)
                    .execute(&mut *self.tx)
                    .await?;
        self.ask(operation).await?;
        Ok(())
    }

    async fn save_summary(&mut self, text: &str, upto: i64) -> Result<(), DbError> {
        let session = &self.held.subject;
        sqlx::query(
            "UPDATE sessions SET summary = $1, summary_to = $2, measured = 0 WHERE id = $3",
        )
        .bind(text)
        .bind(upto)
        .bind(session)
        .execute(&mut *self.tx)
        .await?;
        // The model is not shown these any more, and nobody else can read them.
        sqlx::query("UPDATE messages SET original = '' WHERE session_id = $1 AND seq <= $2 AND original <> ''")
                    .bind(session)
                    .bind(upto)
                    .execute(&mut *self.tx)
                    .await?;
        Ok(())
    }

    async fn operation(&mut self, place: i64, operation: &Operation) -> Result<(), DbError> {
        sqlx::query("INSERT INTO operations (id, session_id, seq, place, call_id, tool, arguments, tool_hash, recovery, standing, tries, updated_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)")
            .bind(&operation.id)
            .bind(&self.held.subject)
            .bind(self.seq)
            .bind(place)
            .bind(&operation.call.id)
            .bind(&operation.call.name)
            .bind(operation.call.arguments.to_string())
            .bind(&operation.tool_hash)
            .bind(operation.recovery.as_str())
            .bind(operation.standing.as_str())
            .bind(operation.tries)
            .bind(self.held.now_ms)
            .execute(&mut *self.tx)
            .await?;
        if operation.standing.waits() {
            self.ask(operation).await?;
        }
        Ok(())
    }

    async fn ask(&mut self, operation: &Operation) -> Result<(), DbError> {
        let Held {
            workspace, subject, ..
        } = self.held;
        approvals::request_call_approval(self.tx, workspace, subject, operation, self.held.now_ms)
            .await
    }

    async fn answer(&mut self, answered: &Answered) -> Result<(), DbError> {
        self.say(answered.message()).await?;
        sqlx::query("UPDATE operations SET standing = 'done', updated_ms = $1 WHERE id = $2")
            .bind(self.held.now_ms)
            .bind(&answered.operation)
            .execute(&mut *self.tx)
            .await?;
        if let Some(later) = &answered.wake {
            let wake = Wake {
                session: &self.held.subject,
                origin: &format!("timer/{}", answered.operation),
                cause: Cause::Timer,
                trigger: "",
                event: "",
                body: &later.body,
                files: &[],
                due_ms: Some(self.held.now_ms.saturating_add(later.in_ms)),
            };
            wakes::put(self.engine, self.tx, &wake).await?;
        }
        if let Some(notes) = &answered.notes {
            sqlx::query("UPDATE sessions SET notes = $1 WHERE id = $2")
                .bind(notes)
                .bind(&self.held.subject)
                .execute(&mut *self.tx)
                .await?;
        }
        Ok(())
    }

    async fn state(&mut self) -> Result<ExecState, DbError> {
        let number = sqlx::query("SELECT unread FROM sessions WHERE id = $1")
            .bind(&self.held.subject)
            .fetch_one(&mut *self.tx)
            .await?
            .try_get("unread")?;
        Ok(ExecState {
            unread: unread(number),
            open: pending_operations(self.tx, &self.held.subject).await?,
        })
    }

    /// What is next, after taking in what came from outside. While calls are still to be made nothing is taken in: their answers belong
    /// right behind them.
    pub async fn next(&mut self) -> Result<(Vec<Entry>, Next), DbError> {
        let mut state = self.state().await?;
        let now = next(&state);
        if !matches!(now, Next::Do(Todo::Think(_)) | Next::End(_)) {
            return Ok((Vec::new(), now));
        }
        let taken = wakes::take(self.engine, self.tx, self.held, self.task, self.seq).await?;
        if let Some(newest) = taken.last() {
            self.seq = newest.seq;
            state.unread = Unread::News;
            self.unread(Unread::News).await?;
        }
        Ok((taken, next(&state)))
    }

    /// Answers the calls that will now never be made, so that the next turn does not make them.
    pub async fn give_up_calls(&mut self) -> Result<(), DbError> {
        for operation in pending_operations(self.tx, &self.held.subject).await? {
            if operation.standing.waits() {
                continue;
            }
            let began =
                operation.standing == Standing::Started && operation.recovery != Recovery::Retry;
            let why = if began {
                "This was under way when the work was cut off: it may have happened."
            } else {
                "This did not run: the work was cut off before."
            };
            let answered = Answered {
                operation: operation.id,
                call_id: operation.call.id,
                output: why.to_owned().into(),
                failed: true,
                wake: None,
                notes: None,
                request: None,
            };
            self.answer(&answered).await?;
        }
        Ok(())
    }
}
