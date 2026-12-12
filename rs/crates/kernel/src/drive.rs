//! One turn of an agent: do what comes next, save it, and look again, until nothing is left to do. Every step is saved before the
//! next one begins, so a server that is lost costs at most the step it was at.

use std::{future::Future, time::Duration};

use futures_util::StreamExt as _;
use loamz_agents_runtime::{End, Ended, Halt, Live, State, TaskError, Work};
use tokio::time::{Instant, sleep_until};

use crate::{
    act::{self, Checked, Tools},
    agent::Agent,
    context,
    event::Event,
    model::{Message, ModelEvent, ModelRequest, ToolCall, Usage},
    next::Todo,
    session::{Cause, Conversation, Entry, Operation, SessionStore, Step, Then},
    tool::Recovery,
};

/// Text is passed on at most this often.
const SHOW_EVERY: Duration = Duration::from_millis(40);

/// Why a turn does not come to its own end.
pub(crate) enum Cut {
    Stopped,
    /// What people are told.
    Failed(String),
    /// The store says so: nothing more can be saved here.
    Task(TaskError),
}

impl From<TaskError> for Cut {
    fn from(error: TaskError) -> Self {
        Self::Task(error)
    }
}

/// Does something for as long as the turn may go on.
pub(crate) async fn within<T>(work: &Work, what: impl Future<Output = T> + Send) -> Result<T, Cut> {
    tokio::select! {
        biased;
        why = work.cut() => Err(if why == Halt::Lost {
            Cut::Task(TaskError::Lost)
        } else {
            Cut::Stopped
        }),
        () = sleep_until(work.deadline()) => Err(Cut::Failed("it took longer than its time limit".into())),
        done = what => Ok(done),
    }
}

pub(crate) fn tell(live: &Live, event: &Event<'_>) {
    live.push(event.kind(), event.data());
}

pub(crate) async fn close(
    store: &dyn SessionStore,
    work: &Work,
    live: &Live,
    cut: Cut,
    said: &str,
) -> Result<Ended, TaskError> {
    let why = match cut {
        Cut::Stopped => "stopped".to_owned(),
        Cut::Failed(why) => why,
        Cut::Task(error) => return Err(error),
    };
    let end = End::Failed(why.clone());
    store.close(&work.task.owned, &end, said).await?;
    tell(live, &Event::Failed { reason: &why });
    Ok(Ended::Closed)
}

pub(crate) struct Turn<'a> {
    store: &'a dyn SessionStore,
    work: &'a Work,
    live: &'a Live,
    agent: Agent,
    tools: Tools,
    talk: Conversation,
    position: i64,
    /// How often the model was asked.
    asked: u32,
    usage: Usage,
    /// What the model says now and is not saved yet.
    said: String,
    /// What it said last.
    last: String,
}

impl<'a> Turn<'a> {
    pub(crate) fn new(
        store: &'a dyn SessionStore,
        work: &'a Work,
        live: &'a Live,
        agent: Agent,
        talk: Conversation,
        position: i64,
    ) -> Self {
        Self {
            store,
            work,
            live,
            tools: Tools::new(&agent),
            agent,
            talk,
            position,
            asked: 0,
            usage: Usage::default(),
            said: String::new(),
            last: String::new(),
        }
    }

    /// What the model was saying when the turn was cut.
    pub(crate) fn said(&self) -> &str {
        &self.said
    }

    pub(crate) async fn go_on(&mut self, mut then: Then) -> Result<Ended, Cut> {
        tell(
            self.live,
            &Event::Started {
                run: &self.work.task.owned.id,
                model: self.agent.model.name(),
            },
        );
        loop {
            let todo = match then {
                Then::Go(todo) => todo,
                Then::Stop => return Err(Cut::Stopped),
                Then::Over { state, reason } => {
                    self.tell_end(state, &reason);
                    return Ok(Ended::Closed);
                }
            };
            match self.work.halt() {
                None => {}
                Some(Halt::Closing) => return Ok(Ended::Left),
                Some(Halt::Stopped) => return Err(Cut::Stopped),
                Some(Halt::Lost) => return Err(Cut::Task(TaskError::Lost)),
            }
            let step = match todo {
                Todo::Think(open) => self.think(&open).await?,
                Todo::Call(operations) => self.call(operations).await?,
                Todo::Check(operation) => self.check(operation).await?,
                Todo::Doubt(operation) => act::doubt(operation),
                Todo::Tell(operation, told) => act::tell(&operation, told),
            };
            then = self.save(step).await?;
        }
    }

    fn tell_end(&self, state: State, reason: &str) {
        let (text, usage) = (self.last.as_str(), self.usage);
        tell(
            self.live,
            &match state {
                State::Done => Event::Completed { text, usage },
                State::Waiting => Event::Waiting,
                _ => Event::Failed { reason },
            },
        );
    }

    async fn save(&mut self, step: Step) -> Result<Then, Cut> {
        self.keep(&step);
        let shown: usize = self
            .talk
            .entries
            .iter()
            .map(|e| context::tokens(&e.message))
            .sum();
        let reserve = shown
            + context::text_tokens(&self.agent.instructions)
            + context::text_tokens(&self.talk.session.summary)
            + self.tools.tokens
            + self.agent.limits.max_output_tokens as usize;
        let saved = self
            .store
            .save(
                &self.work.task.owned,
                &step,
                i64::try_from(reserve).unwrap_or(i64::MAX),
            )
            .await?;
        if let Step::Said { text, .. } = step {
            self.said.clear();
            self.last = text;
        }
        self.position = saved.position;
        self.talk.entries.extend(saved.taken);
        self.live
            .at(saved.position, self.work.task.owned.generation);
        Ok(saved.then)
    }

    /// The same change to the conversation here as the store makes there, so that it is read only once.
    fn keep(&mut self, step: &Step) {
        let messages = match step {
            Step::Look | Step::Ask(_) => return,
            Step::Summary { text, upto, .. } => {
                self.talk.session.summary.clone_from(text);
                self.talk.entries.retain(|e| e.seq > *upto);
                return;
            }
            Step::Said {
                text, operations, ..
            } => {
                let calls = operations.iter().map(|o| o.call.clone()).collect();
                vec![Message::assistant(text.clone(), calls)]
            }
            Step::Answered(answers) => answers
                .iter()
                .map(|answered| {
                    if let Some(notes) = &answered.notes {
                        self.talk.session.notes.clone_from(notes);
                    }
                    answered.message()
                })
                .collect(),
        };
        for message in messages {
            self.position += 1;
            self.talk.entries.push(Entry {
                seq: self.position,
                cause: Cause::Agent,
                at_ms: 0,
                message,
            });
        }
    }

    /// Asks the model, or first for a summary when the conversation has become too long to show.
    async fn think(&mut self, open: &[Operation]) -> Result<Step, Cut> {
        if self.asked >= self.agent.limits.max_calls {
            return Err(Cut::Failed(
                "the agent used all the steps it is allowed without finishing".into(),
            ));
        }
        self.asked += 1;
        let messages = context::build(&self.agent.instructions, &self.talk, open);
        let size: usize = messages.iter().map(context::tokens).sum();
        let room = self.agent.limits.context_tokens;
        if (size + self.tools.tokens) * 10 > room * 6
            && let Some(begin) = context::split(&self.talk.entries, room * 3 / 10)
        {
            return self.summarise(begin).await;
        }
        let request = ModelRequest {
            messages,
            tools: self.tools.specs.clone(),
            max_output_tokens: self.agent.limits.max_output_tokens,
        };
        let work = self.work;
        let (calls, usage) = within(work, self.listen(request, true)).await??;
        Ok(Step::Said {
            text: self.said.clone(),
            operations: self.operations(calls),
            usage,
            pinned: self.agent.version.clone(),
        })
    }

    fn operations(&self, calls: Vec<ToolCall>) -> Vec<Operation> {
        calls
            .into_iter()
            .map(|call| self.tools.operation(call, self.agent.ask_first))
            .collect()
    }

    async fn summarise(&mut self, begin: usize) -> Result<Step, Cut> {
        let (older, _) = self.talk.entries.split_at(begin);
        let upto = older.last().map_or(0, |e| e.seq);
        let request = ModelRequest {
            messages: context::to_summarise(&self.talk.session.summary, older),
            tools: Vec::new(),
            max_output_tokens: self.agent.limits.max_output_tokens,
        };
        let work = self.work;
        let heard = within(work, self.listen(request, false)).await;
        // It is not something the agent said: it must not be kept as such when the turn is cut here.
        let text = std::mem::take(&mut self.said);
        let (_, usage) = heard??;
        Ok(Step::Summary { text, upto, usage })
    }

    /// Listens to the model until it has finished, passing its text on. What it has said so far is in `said` all the while.
    async fn listen(
        &mut self,
        request: ModelRequest,
        show: bool,
    ) -> Result<(Vec<ToolCall>, Usage), Cut> {
        let mut events = self.agent.model.stream(request);
        let (mut calls, mut shown) = (Vec::new(), 0);
        let mut next_show = Instant::now();
        loop {
            let behind = show && shown < self.said.len();
            let event = tokio::select! {
                event = events.next() => event,
                () = sleep_until(next_show), if behind => {
                    let text = &self.said[shown..];
                    tell(self.live, &Event::Delta { text });
                    shown = self.said.len();
                    next_show = Instant::now() + SHOW_EVERY;
                    continue;
                }
            };
            match event {
                Some(Ok(ModelEvent::Delta(text))) => self.said.push_str(&text),
                Some(Ok(ModelEvent::Call(call))) => calls.push(call),
                Some(Ok(ModelEvent::Done(usage))) => {
                    if behind {
                        let text = &self.said[shown..];
                        tell(self.live, &Event::Delta { text });
                    }
                    self.usage = self.usage.plus(usage);
                    return Ok((calls, usage));
                }
                Some(Err(error)) => return Err(Cut::Failed(error.to_string())),
                None => {
                    return Err(Cut::Failed("the model stopped without finishing".into()));
                }
            }
        }
    }

    async fn call(&self, operations: Vec<Operation>) -> Result<Step, Cut> {
        if let Some(changed) = operations.iter().find_map(|o| self.tools.changed(o)) {
            return Ok(Step::Ask(changed));
        }
        // What only reads can be run again without harm, so nobody has to know that it was started.
        if let [operation] = operations.as_slice()
            && operation.recovery != Recovery::Retry
            && !self
                .store
                .start(&self.work.task.owned, &operation.id)
                .await?
        {
            return Err(Cut::Stopped);
        }
        for Operation { call, .. } in &operations {
            let (id, name, arguments) = (&call.id, &call.name, &call.arguments);
            tell(
                self.live,
                &Event::ToolStarted {
                    id,
                    name,
                    arguments,
                },
            );
        }
        let limit = self.agent.limits.tool_timeout;
        let Some(answers) = within(self.work, self.tools.call(&operations, limit)).await? else {
            // It may have happened or not. Seen from the saved state that is the same as a server that was lost in the middle of it.
            return Ok(Step::Look);
        };
        for (answered, Operation { call, .. }) in answers.iter().zip(&operations) {
            tell(
                self.live,
                &Event::ToolFinished {
                    id: &call.id,
                    name: &call.name,
                    ok: !answered.failed,
                    output: &answered.output.text,
                },
            );
        }
        Ok(Step::Answered(answers))
    }

    async fn check(&self, operation: Operation) -> Result<Step, Cut> {
        let limit = self.agent.limits.tool_timeout;
        match within(self.work, self.tools.check(&operation, limit)).await? {
            Checked::Happened(answered) => Ok(Step::Answered(vec![answered])),
            Checked::DidNot => self.call(vec![operation]).await,
            Checked::Unknown => Ok(act::doubt(operation)),
        }
    }
}
