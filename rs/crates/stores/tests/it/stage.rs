//! A whole agent on a real database: the runtime, the loop and the store as they are, with a model and tools that a test writes.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use futures_util::StreamExt as _;
use loamz_agents_kernel::{
    Agent, AgentLoop, Answer, Approval, Closed, Conversation, Entry, Message, Model, ModelError,
    ModelEvent, ModelRequest, Original, Outcome, Prepare, Recovery, Role, Rules, Saved, Session,
    SessionStore, Step, Tool, ToolCall, ToolError, ToolSpec, TurnLimits, Usage, model::ModelStream,
};
use loamz_agents_runtime::{
    BadSchedule, End, Executor, Kind, Limits, Lives, Owned, Places, Runtime, State, Task,
    TaskError, Timing,
};
use loamz_agents_stores::{
    ApprovalDecision, Approvals, Db, DecisionResult, NewMessage, NewSession, NewTrigger,
    PendingApproval, Sent, SessionKind, Sessions, Tasks, TriggerTarget, Triggers, When,
};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use crate::db;

/// What the model does with what it is shown. It depends on nothing else, so asking it again gives the same.
type Brain = dyn Fn(&ModelRequest) -> Reply + Send + Sync;

#[derive(Clone, Debug)]
pub enum Reply {
    Text(String),
    Calls(Vec<(&'static str, &'static str)>),
    /// One call, with these arguments.
    Call(&'static str, Value),
    /// A text with a thought behind it, which the provider wants back.
    Thinks(&'static str),
    /// Says this and then nothing more.
    Hangs(&'static str),
    Fails,
}

pub fn text(text: impl Into<String>) -> Reply {
    Reply::Text(text.into())
}

/// A message without files.
pub const fn words<'a>(id: &'a str, text: &'a str) -> NewMessage<'a> {
    NewMessage {
        id,
        text,
        files: &[],
    }
}

/// The newest thing the model is shown.
pub fn newest(request: &ModelRequest) -> &Message {
    request.messages.last().expect("a message")
}

pub struct Fake {
    brain: Box<Brain>,
    pub asked: Mutex<Vec<ModelRequest>>,
}

fn asks(id: &str, name: &str, arguments: Value) -> ModelEvent {
    ModelEvent::Call(ToolCall {
        id: id.into(),
        name: name.into(),
        arguments,
    })
}

impl Model for Fake {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let reply = (self.brain)(&request);
        let shown: usize = request.messages.iter().map(|m| m.text.len() / 4).sum();
        self.asked.lock().expect("lock").push(request);
        let done = Ok(ModelEvent::Done(Usage {
            input_tokens: shown.max(100) as u64,
            output_tokens: 10,
            cached_tokens: 40,
        }));
        let delta = |text: String| Ok(ModelEvent::Delta(text));
        let thought = |about: &str| {
            Ok(ModelEvent::Original(Original {
                model: "fake".into(),
                items: vec![json!({"about": about})],
            }))
        };
        match reply {
            Reply::Text(text) => futures_util::stream::iter([delta(text), done]).boxed(),
            Reply::Thinks(text) => {
                futures_util::stream::iter([delta(text.into()), thought(text), done]).boxed()
            }
            Reply::Calls(calls) => {
                let calls = calls
                    .into_iter()
                    .map(|(id, name)| Ok(asks(id, name, json!({"for": id}))));
                futures_util::stream::iter(calls.chain([done]).collect::<Vec<_>>()).boxed()
            }
            Reply::Call(name, arguments) => {
                futures_util::stream::iter([Ok(asks(name, name, arguments)), done]).boxed()
            }
            Reply::Hangs(text) => futures_util::stream::iter([delta(text.into())])
                .chain(futures_util::stream::pending())
                .boxed(),
            Reply::Fails => {
                futures_util::stream::iter([Err(ModelError::Provider("no".into()))]).boxed()
            }
        }
    }
}

type Act = dyn Fn(&str, &Value) -> Result<Answer, ToolError> + Send + Sync;

pub struct Doer {
    name: &'static str,
    pub rules: Mutex<Rules>,
    act: Box<Act>,
    takes: Duration,
    /// The operation of every call that was made.
    pub made: Mutex<Vec<String>>,
}

impl Doer {
    pub fn new(name: &'static str, recovery: Recovery, approval: Approval) -> Arc<Self> {
        Self::acting(name, recovery, approval, Duration::ZERO, |_, _| {
            Ok("done".to_owned().into())
        })
    }

    pub fn acting(
        name: &'static str,
        recovery: Recovery,
        approval: Approval,
        takes: Duration,
        act: impl Fn(&str, &Value) -> Result<Answer, ToolError> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            name,
            rules: Mutex::new(Rules { recovery, approval }),
            act: Box::new(act),
            takes,
            made: Mutex::default(),
        })
    }

    pub fn made(&self) -> Vec<String> {
        self.made.lock().expect("lock").clone()
    }
}

#[async_trait]
impl Tool for Doer {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.into(),
            description: String::new(),
            parameters: json!({"type": "object"}),
        }
    }

    fn rules(&self) -> Rules {
        *self.rules.lock().expect("lock")
    }

    async fn call(&self, operation: &str, arguments: Value) -> Result<Answer, ToolError> {
        self.made.lock().expect("lock").push(operation.to_owned());
        sleep(self.takes).await;
        (self.act)(operation, &arguments)
    }

    async fn outcome(&self, operation: &str) -> Result<Outcome, ToolError> {
        Ok(if self.made().iter().any(|o| o == operation) {
            Outcome::Happened("it did happen".to_owned().into())
        } else {
            Outcome::DidNotHappen
        })
    }
}

/// A store that loses its server once: at the nth time that something is saved, before or after it is.
struct Crashes {
    inner: Sessions,
    at: usize,
    after: bool,
    count: AtomicUsize,
}

impl Crashes {
    fn now(&self) -> bool {
        self.count.fetch_add(1, Ordering::SeqCst) == self.at
    }

    fn crash() -> TaskError {
        TaskError::Store("the server is gone".into())
    }
}

#[async_trait]
impl SessionStore for Crashes {
    async fn conversation(&self, session: &str) -> Result<Conversation, TaskError> {
        self.inner.conversation(session).await
    }

    async fn save(&self, owned: &Owned, step: &Step, reserve: i64) -> Result<Saved, TaskError> {
        let crash = self.now();
        if crash && !self.after {
            return Err(Self::crash());
        }
        let saved = self.inner.save(owned, step, reserve).await?;
        if crash { Err(Self::crash()) } else { Ok(saved) }
    }

    async fn start(&self, owned: &Owned, operation: &str) -> Result<bool, TaskError> {
        let crash = self.now();
        if crash && !self.after {
            return Err(Self::crash());
        }
        let started = self.inner.start(owned, operation).await?;
        if crash {
            Err(Self::crash())
        } else {
            Ok(started)
        }
    }

    async fn close(&self, owned: &Owned, end: &End, said: &str) -> Result<Closed, TaskError> {
        self.inner.close(owned, end, said).await
    }
}

struct Crew {
    model: Arc<Fake>,
    tools: Vec<Arc<dyn Tool>>,
    ask_first: bool,
    limits: TurnLimits,
}

#[async_trait]
impl Prepare for Crew {
    async fn prepare(&self, _: &Task, _: &Session) -> Result<Agent, String> {
        Ok(Agent {
            version: "1".into(),
            instructions: "Be brief.".into(),
            model: self.model.clone(),
            tools: self.tools.clone(),
            identity: "ana".into(),
            ask_first: self.ask_first,
            limits: self.limits,
        })
    }
}

/// How a test wants its agent.
pub struct Script {
    brain: Box<Brain>,
    tools: Vec<Arc<dyn Tool>>,
    pub ask_first: bool,
    pub limits: TurnLimits,
    /// How long a turn may take.
    pub time: Duration,
    /// Loses the server at the nth save, before it or after it.
    pub crash: Option<(usize, bool)>,
}

impl Script {
    pub fn new(brain: impl Fn(&ModelRequest) -> Reply + Send + Sync + 'static) -> Self {
        Self {
            brain: Box::new(brain),
            tools: Vec::new(),
            ask_first: false,
            limits: TurnLimits::default(),
            time: Duration::from_mins(1),
            crash: None,
        }
    }

    pub fn tool(mut self, tool: Arc<dyn Tool>) -> Self {
        self.tools.push(tool);
        self
    }
}

pub struct Stage {
    pub db: Db,
    pub sessions: Sessions,
    pub approvals: Approvals,
    pub model: Arc<Fake>,
    pub runtime: Runtime,
    pub lives: Lives,
}

impl Stage {
    pub async fn new(script: Script) -> Self {
        Self::on(db().await, script).await
    }

    pub async fn on(db: Db, script: Script) -> Self {
        let sessions = Sessions::new(db.clone());
        let model = Arc::new(Fake {
            brain: script.brain,
            asked: Mutex::default(),
        });
        let store: Arc<dyn SessionStore> = match script.crash {
            None => Arc::new(sessions.clone()),
            Some((at, after)) => Arc::new(Crashes {
                inner: sessions.clone(),
                at,
                after,
                count: AtomicUsize::new(0),
            }),
        };
        let lives = Lives::default();
        let agents = AgentLoop {
            store,
            prepare: Arc::new(Crew {
                model: model.clone(),
                tools: script.tools,
                ask_first: script.ask_first,
                limits: script.limits,
            }),
            lives: lives.clone(),
        };
        let limits = Limits {
            places: 8,
            time: script.time,
        };
        let runtime = Runtime::new(
            Arc::new(Tasks::new(db.clone())),
            Places::new(limits, limits, limits),
            Timing {
                beat: Duration::from_millis(30),
                look: Duration::from_millis(30),
                grace: Duration::from_secs(2),
            },
        );
        runtime
            .start(HashMap::from([(
                Kind::Agent,
                Arc::new(agents) as Arc<dyn Executor>,
            )]))
            .await;
        Self {
            approvals: Approvals::new(db.clone()),
            db,
            sessions,
            model,
            runtime,
            lives,
        }
    }

    pub async fn chat(&self) -> String {
        self.session(SessionKind::Chat, None).await
    }

    pub async fn session(&self, kind: SessionKind, key: Option<&str>) -> String {
        let new = NewSession {
            workspace: "w1",
            agent: "a1",
            key,
            kind,
            owner: "ana",
            title: "",
            version: 0,
        };
        self.sessions.create(&new).await.expect("session")
    }

    /// Ana writes.
    pub async fn say(&self, session: &str, id: &str, text: &str) {
        let person = Some(("ana", self.runtime.server()));
        let message = words(id, text);
        let sent = self.sessions.send("w1", session, &message, person).await;
        assert!(matches!(sent.expect("send"), Sent::Accepted(_)));
    }

    /// Waits until the session has nothing under way, and tells how its last turn ended.
    pub async fn rest(&self, session: &str) -> (State, String) {
        let begun = Instant::now();
        loop {
            let row = sqlx::query_as::<_, (String, String, i64)>("SELECT state, reason, (SELECT COUNT(*) FROM tasks q WHERE q.line = $1 AND (q.state = 'running' OR (q.state = 'queued' AND q.due_ms < q.created_ms + 1000))) FROM tasks WHERE line = $1 AND state <> 'queued' ORDER BY started_ms DESC, finished_ms DESC LIMIT 1")
                .bind(session)
                .fetch_optional(self.db.pool())
                .await
                .expect("sql");
            if let Some((state, reason, 0)) = &row {
                return (State::parse(state).expect("state"), reason.clone());
            }
            assert!(begun.elapsed() < Duration::from_secs(10), "{row:?}");
            sleep(Duration::from_millis(5)).await;
        }
    }

    pub async fn said(&self, session: &str) -> Vec<Entry> {
        self.sessions.said_after(session, 0).await.expect("said")
    }

    /// The conversation in short: who said what, and which tools were called.
    pub async fn story(&self, session: &str) -> Vec<String> {
        self.said(session)
            .await
            .into_iter()
            .map(|e| {
                let calls: Vec<_> = e.message.calls.iter().map(|c| c.name.as_str()).collect();
                let who = match e.message.role {
                    Role::User => e.cause.as_str(),
                    other => other.as_str(),
                };
                format!("{who}: {}{}", e.message.text, calls.join("+"))
            })
            .collect()
    }

    /// Ana adds a trigger to one of her always-on agents.
    pub async fn trigger(
        &self,
        session: &str,
        when: When<'_>,
        message: &str,
    ) -> Result<String, BadSchedule> {
        let new = NewTrigger {
            workspace: "w1",
            target: TriggerTarget::AlwaysOnAgent(session),
            when,
            message,
            by: "ana",
        };
        Triggers::new(self.db.clone()).add(&new).await.expect("sql")
    }

    /// What waits for Ana.
    pub async fn waiting(&self) -> Vec<PendingApproval> {
        let waiting = self.approvals.waiting_for("w1", "ana").await;
        waiting.expect("waiting")
    }

    pub async fn verdict(&self, id: &str, by: &str, yes: bool, comment: &str) -> DecisionResult {
        let server = self.runtime.server();
        let verdict = ApprovalDecision {
            by,
            yes,
            comment,
            server,
        };
        let decided = self.approvals.decide("w1", id, &verdict).await;
        decided.expect("decide")
    }

    /// Ana decides the only question that waits.
    pub async fn decide(&self, yes: bool) -> String {
        let waits = self.waiting().await;
        assert_eq!(waits.len(), 1, "{waits:?}");
        let decided = self.verdict(&waits[0].id, "ana", yes, "").await;
        assert_eq!(decided, DecisionResult::Recorded);
        waits[0].question.clone()
    }
}
