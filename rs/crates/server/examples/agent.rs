//! One agent in a terminal, on the same runtime, kernel and store as the server: a way to try what the kernel does without the rest.
//!
//! ```text
//! LOAMZ_AGENTS_OPENAI_API_KEY=… cargo run -p loamz-agents-server --example agent -- sqlite:agent.db?mode=rwc
//! ```
//!
//! Type to talk to it. `/event …` publishes an event it listens to, `/every` wakes it every minute, `/yes` and `/no` decide what it asks,
//! `/stop` stops its turn. End the program in the middle of something and start it again: it goes on (after 15 seconds, when it is sure
//! that the old one is gone).
#![allow(clippy::print_stdout)]

use std::{collections::HashMap, io::Write as _, sync::Arc, time::Duration};

use async_trait::async_trait;
use loamz_agents_kernel::{
    Agent, AgentLoop, Answer, Approval, Prepare, Recovery, Rules, Session, Tool, ToolError,
    ToolSpec, Topic, TurnLimits, WakeMe, WriteNotes,
};
use loamz_agents_providers::OpenAi;
use loamz_agents_runtime::{
    Executor, Kind, Limits, Lives, Places, Runtime, Seen, Task, Timing, saved_id,
};
use loamz_agents_stores::{
    ApprovalDecision, Approvals, Db, Events, NewEvent, NewMessage, NewSession, NewTrigger,
    SessionKind, Sessions, Tasks, TriggerTarget, Triggers, When,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, BufReader};

type Failure = Box<dyn std::error::Error + Send + Sync>;

const WORKSPACE: &str = "terminal";
const INSTRUCTIONS: &str = "You look after a small shop. Be brief. When stock changes, write a report first, and then email the owner what matters. Use wake_me when something should be looked at later.";

/// Takes a while and changes nothing: end the program here to see it run again.
struct Report;

#[async_trait]
impl Tool for Report {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "stock_report".into(),
            description: "Counts the stock. Takes ten seconds.".into(),
            parameters: json!({"type": "object", "properties": {}}),
        }
    }

    fn rules(&self) -> Rules {
        Rules::READ
    }

    async fn call(&self, _: &str, _: Value) -> Result<Answer, ToolError> {
        tokio::time::sleep(Duration::from_secs(10)).await;
        Ok("apples: 3 (low), pears: 120, plums: 0 (none left)"
            .to_owned()
            .into())
    }
}

/// Changes the world outside: a person agrees first, and it is never run twice by itself.
struct Email;

#[async_trait]
impl Tool for Email {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "send_email".into(),
            description: "Sends an email to the owner.".into(),
            parameters: json!({"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}),
        }
    }

    fn rules(&self) -> Rules {
        Rules {
            recovery: Recovery::Ask,
            approval: Approval::Always,
        }
    }

    async fn call(&self, _: &str, arguments: Value) -> Result<Answer, ToolError> {
        println!("\n  *** email sent: {}", arguments["text"]);
        Ok("sent".to_owned().into())
    }
}

struct Shop(Arc<OpenAi>);

#[async_trait]
impl Prepare for Shop {
    async fn prepare(&self, _: &Task, _: &Session) -> Result<Agent, String> {
        Ok(Agent {
            version: "1".into(),
            instructions: INSTRUCTIONS.into(),
            model: self.0.clone(),
            tools: vec![
                Arc::new(Report),
                Arc::new(Email),
                Arc::new(WakeMe),
                Arc::new(WriteNotes),
            ],
            identity: "shop".into(),
            ask_first: true,
            limits: TurnLimits::default(),
        })
    }
}

/// Prints what happens in the session, as a browser would show it.
async fn show(lives: Lives, session: String, from: i64) {
    let mut watch = lives.of(&session).watch(from);
    loop {
        let Seen::Parts(parts) = watch.next().await else {
            continue;
        };
        for part in parts {
            let data: Value = serde_json::from_str(&part.data).unwrap_or_default();
            let field = |name: &str| data[name].as_str().unwrap_or_default().to_owned();
            match part.kind {
                "message.delta" => print!("{}", field("text")),
                "tool.started" => println!("\n  [{} {}]", field("name"), data["arguments"]),
                "tool.finished" => println!("  [{} -> {}]", field("name"), field("output")),
                "run.waiting" => println!("\n  [it waits for your /yes or /no]"),
                "run.failed" => println!("\n  [{}]", field("reason")),
                kind => println!("\n  [{kind}]"),
            }
        }
        let _ = std::io::stdout().flush();
    }
}

async fn obey(
    line: &str,
    count: u128,
    session: &str,
    db: &Db,
    runtime: &Runtime,
) -> Result<(), Failure> {
    let sessions = Sessions::new(db.clone());
    match line {
        "/yes" | "/no" => {
            let approvals = Approvals::new(db.clone());
            for waiting in approvals.waiting_in(WORKSPACE, session).await? {
                let arguments = waiting.call.map(|call| call.arguments.to_string());
                let arguments = arguments.unwrap_or_default();
                println!("  [{} {arguments} {}]", waiting.question, &line[1..]);
                let decision = ApprovalDecision {
                    by: "you",
                    yes: line == "/yes",
                    comment: "",
                    server: runtime.server(),
                };
                approvals.decide(WORKSPACE, &waiting.id, &decision).await?;
            }
        }
        "/every" => {
            let every = When::Schedule {
                cron: "* * * * *",
                zone: "UTC",
            };
            let body = "Say in one short sentence that you are awake.";
            let trigger = NewTrigger {
                workspace: WORKSPACE,
                target: TriggerTarget::AlwaysOnAgent(session),
                when: every,
                message: body,
                by: "you",
            };
            Triggers::new(db.clone()).add(&trigger).await??;
        }
        "/stop" => {
            if let Some(id) = Tasks::new(db.clone()).current(session).await? {
                runtime.stop(WORKSPACE, &id).await?;
            }
        }
        line => {
            let id = count.to_string();
            if let Some(body) = line.strip_prefix("/event ") {
                let event = NewEvent {
                    topic: &Topic::new("stock")?,
                    id: &id,
                    body,
                    person: None,
                };
                let published = Events::new(db.clone()).publish(WORKSPACE, &event).await?;
                println!("  [{published:?}]");
            } else {
                let message = NewMessage {
                    id: &id,
                    text: line,
                    files: &[],
                };
                let sent = sessions.send(WORKSPACE, session, &message, None).await?;
                println!("  [{sent:?}]");
            }
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Failure> {
    let url = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "sqlite:agent.db?mode=rwc".into());
    let key = std::env::var("LOAMZ_AGENTS_OPENAI_API_KEY")?;
    let base = std::env::var("LOAMZ_AGENTS_OPENAI_BASE_URL")
        .unwrap_or_else(|_| "https://api.openai.com".into());
    let name = std::env::var("LOAMZ_AGENTS_MODEL").unwrap_or_else(|_| "gpt-5.4-mini".into());
    let db = Db::connect(&url).await?;
    let (sessions, lives) = (Sessions::new(db.clone()), Lives::default());
    let agents = AgentLoop {
        store: Arc::new(sessions.clone()),
        prepare: Arc::new(Shop(Arc::new(OpenAi::new(&base, key, &name)))),
        lives: lives.clone(),
    };
    let limits = Limits {
        places: 4,
        time: Duration::from_mins(5),
    };
    let runtime = Runtime::new(
        Arc::new(Tasks::new(db.clone())),
        Places::new(limits, limits, limits),
        Timing::default(),
    );
    let session = sessions
        .create(&NewSession {
            workspace: WORKSPACE,
            agent: "shop",
            key: Some("main"),
            kind: SessionKind::AlwaysOn,
            owner: "you",
            title: "Shop",
            version: 0,
        })
        .await?;
    let triggers = Triggers::new(db.clone());
    if triggers.of_agent(WORKSPACE, &session).await?.is_empty() {
        let stock = Topic::new("stock")?;
        let trigger = NewTrigger {
            workspace: WORKSPACE,
            target: TriggerTarget::AlwaysOnAgent(&session),
            when: When::Topic(&stock),
            message: "",
            by: "you",
        };
        triggers.add(&trigger).await??;
    }
    let said = sessions.said_after(&session, 0).await?;
    for entry in &said {
        println!("{}: {}", entry.message.role.as_str(), entry.message.text);
    }
    let from = saved_id(said.last().map_or(0, |e| e.seq));
    tokio::spawn(show(lives, session.clone(), from));
    let agents: Arc<dyn Executor> = Arc::new(agents);
    runtime.start(HashMap::from([(Kind::Agent, agents)])).await;

    let mut typed = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = typed.next_line().await? {
        let count = std::time::UNIX_EPOCH.elapsed()?.as_micros();
        if !line.trim().is_empty() {
            obey(line.trim(), count, &session, &db, &runtime).await?;
        }
    }
    runtime.close().await;
    Ok(())
}
