//! The load that the design promises to carry (`docs/design/hld.md`, scale), on a throw-away `PostgreSQL` with a model that only
//! pretends. Two servers run in this process; one of them is killed on the way.
//!
//! ```text
//! cargo run --release -p loamz-agents-stores --example load -- postgres://…/empty_database
//! ```
#![allow(clippy::print_stdout, clippy::cast_precision_loss)]

use std::{collections::HashMap, sync::Arc, time::Duration};

use async_trait::async_trait;
use futures_util::{StreamExt as _, future::join_all};
use loamz_agents_kernel::{
    Agent, AgentLoop, Answer, Model, ModelEvent, ModelRequest, Prepare, Role, Rules, Session, Tool,
    ToolCall, ToolError, ToolSpec, Topic, TurnLimits, Usage, model::ModelStream,
};
use loamz_agents_runtime::{Executor, Kind, Limits, Lives, Places, Runtime, Seen, Task, Timing};
use loamz_agents_stores::{
    Db, Events, NewEvent, NewMessage, NewSession, NewTrigger, PublishResult, Sent, SessionKind,
    Sessions, Tasks, TriggerTarget, Triggers, When,
};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

type Failure = Box<dyn std::error::Error + Send + Sync>;

const CHATS: usize = 1000;
const CHAT_WORKSPACES: usize = 10;
const LISTENERS: usize = 1000;
const EVENTS: usize = 100;
const LONG: usize = 40;

/// Looks something up twice and then answers; every answer takes six seconds and comes a word at a time.
struct Slow;

impl Model for Slow {
    fn name(&self) -> &'static str {
        "slow"
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let quick = request.messages[0].text == "quick";
        let last = request.messages.iter().rev();
        let answers = last.take_while(|m| m.role != Role::User).count() / 2;
        let words = if quick { 0 } else { 150 };
        let end = if answers < 2 && !quick {
            vec![ModelEvent::Call(ToolCall {
                id: format!("c{answers}"),
                name: "look".into(),
                arguments: json!({}),
            })]
        } else {
            vec![ModelEvent::Delta("done".into())]
        };
        let done = ModelEvent::Done(Usage {
            input_tokens: 6000,
            output_tokens: 600,
            cached_tokens: 0,
        });
        futures_util::stream::iter(0..words)
            .then(|_| async {
                sleep(Duration::from_millis(40)).await;
                ModelEvent::Delta("word ".into())
            })
            .chain(futures_util::stream::iter(end))
            .chain(futures_util::stream::iter([done]))
            .map(Ok)
            .boxed()
    }
}

struct Look;

#[async_trait]
impl Tool for Look {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "look".into(),
            description: String::new(),
            parameters: json!({"type": "object"}),
        }
    }

    fn rules(&self) -> Rules {
        Rules::READ
    }

    async fn call(&self, _: &str, _: Value) -> Result<Answer, ToolError> {
        sleep(Duration::from_millis(200)).await;
        Ok("seen".to_owned().into())
    }
}

struct Crew;

#[async_trait]
impl Prepare for Crew {
    async fn prepare(&self, _: &Task, session: &Session) -> Result<Agent, String> {
        Ok(Agent {
            version: "1".into(),
            instructions: session.agent.clone(),
            model: Arc::new(Slow),
            tools: vec![Arc::new(Look)],
            identity: String::new(),
            ask_first: false,
            limits: TurnLimits::default(),
        })
    }
}

struct Server {
    runtime: Runtime,
    lives: Lives,
    sessions: Sessions,
    events: Events,
    triggers: Triggers,
}

async fn server(url: &str) -> Result<Server, Failure> {
    let db = Db::connect(url).await?;
    let (sessions, lives) = (Sessions::new(db.clone()), Lives::default());
    let events = Events::new(db.clone());
    let triggers = Triggers::new(db.clone());
    let agents = AgentLoop {
        store: Arc::new(sessions.clone()),
        prepare: Arc::new(Crew),
        lives: lives.clone(),
    };
    let limits = |places, minutes| Limits {
        places,
        time: Duration::from_mins(minutes),
    };
    let runtime = Runtime::new(
        Arc::new(Tasks::new(db)),
        Places::new(limits(600, 5), limits(150, 30), limits(4, 30)),
        Timing::default(),
    );
    runtime
        .start(HashMap::from([(
            Kind::Agent,
            Arc::new(agents) as Arc<dyn Executor>,
        )]))
        .await;
    Ok(Server {
        runtime,
        lives,
        sessions,
        events,
        triggers,
    })
}

const fn words(text: &str) -> NewMessage<'_> {
    NewMessage {
        id: "m",
        text,
        files: &[],
    }
}

fn report(what: &str, mut took: Vec<Duration>) {
    took.sort_unstable();
    let at = |part: usize| {
        took.get(took.len() * part / 100)
            .copied()
            .unwrap_or_default()
    };
    let (middle, most, last) = (at(50), at(95), took.last().copied().unwrap_or_default());
    println!(
        "{what}: {} times, p50 {middle:.0?}, p95 {most:.0?}, most {last:.0?}",
        took.len()
    );
}

async fn number(db: &Db, sql: &'static str) -> Result<i64, Failure> {
    Ok(sqlx::query_scalar(sql).fetch_one(db.pool()).await?)
}

const COMMITS: &str =
    "SELECT CAST(xact_commit AS BIGINT) FROM pg_stat_database WHERE datname = current_database()";

/// What a database transaction rate is while something goes on.
async fn rate(db: &Db, what: &str, time: Duration) -> Result<(), Failure> {
    let before = number(db, COMMITS).await?;
    sleep(time).await;
    let done = (number(db, COMMITS).await? - before) as f64;
    println!(
        "{what}: {:.0} transactions a second",
        done / time.as_secs_f64()
    );
    Ok(())
}

/// Sessions that sleep until tomorrow, and sessions that wait for a person: they must not cost anything.
async fn sleepers(db: &Db) -> Result<(), Failure> {
    for sql in [
        "INSERT INTO sessions (id, workspace, agent, key, kind, owner, title, pinned, notes, summary, summary_to, unread, created_ms, updated_ms) SELECT 'sleep' || n, 'sleep' || (n % 200), 'a', 'k' || n, 'always_on', 'ana', '', '', '', '', 0, 0, 0, 0 FROM generate_series(1, 110000) n",
        "INSERT INTO wakes SELECT 'w' || n, 'sleep' || n, 'o', 'timer', '', '', 'x', 4102444800000, 0 FROM generate_series(1, 100000) n",
        "INSERT INTO tasks (id, workspace, kind, subject, line, lane, state, generation, server, lease_ms, due_ms, stop, lost, person, bound, pinned, reason, created_ms, started_ms, finished_ms) SELECT 't' || n, 'sleep' || (n % 200), 'agent', 'sleep' || n, 'sleep' || n, 'background', CASE WHEN n <= 100000 THEN 'queued' ELSE 'waiting' END, 0, '', 0, 4102444800000, 0, 0, '', '', '', '', 0, 0, 0 FROM generate_series(1, 110000) n",
        "INSERT INTO operations SELECT 'o' || n, 'sleep' || n, 1, 0, 'c', 'pay', '{}', '', 'ask', 'approval', 0, 0 FROM generate_series(100001, 110000) n",
        "INSERT INTO approvals (id, workspace, operation_id, step_id, question, state, decided_by, created_ms, decided_ms) SELECT 'p' || n, 'sleep' || (n % 200), 'o' || n, '', 'Run pay?', 'waiting', '', 0, 0 FROM generate_series(100001, 110000) n",
        "ANALYZE",
    ] {
        sqlx::query(sql).execute(db.pool()).await?;
    }
    Ok(())
}

/// A person writes and waits: how long until it is accepted, and from then until the agent begins.
async fn chat(server: &Server, n: usize) -> Result<(Duration, Duration, bool), Failure> {
    let workspace = format!("chat{}", n % CHAT_WORKSPACES);
    let session = server
        .sessions
        .create(&NewSession {
            workspace: &workspace,
            agent: "chatty",
            key: None,
            kind: SessionKind::Chat,
            owner: "ana",
            title: "t",
            version: 0,
        })
        .await?;
    let mut watch = server.lives.of(&session).watch(0);
    let begun = Instant::now();
    let person = Some(("ana", server.runtime.server()));
    let sent = server
        .sessions
        .send(&workspace, &session, &words("hello"), person)
        .await?;
    assert!(matches!(sent, Sent::Accepted(_)));
    let accepted = begun.elapsed();
    let (mut started, mut ok) = (None, false);
    loop {
        let Seen::Parts(parts) = watch.next().await else {
            continue;
        };
        started.get_or_insert_with(|| begun.elapsed().saturating_sub(accepted));
        if let Some(end) = parts
            .iter()
            .find(|p| matches!(p.kind, "run.completed" | "run.failed"))
        {
            ok |= end.kind == "run.completed";
            return Ok((accepted, started.unwrap_or_default(), ok));
        }
    }
}

async fn chats(server: &Server, what: &str, many: usize, over: Duration) -> Result<(), Failure> {
    let gap = over / u32::try_from(many)?;
    let all = (0..many).map(|n| async move {
        sleep(gap * u32::try_from(n).unwrap_or_default()).await;
        chat(server, n).await
    });
    let all: Vec<_> = join_all(all).await.into_iter().collect::<Result<_, _>>()?;
    report(
        &format!("{what}, accepted"),
        all.iter().map(|c| c.0).collect(),
    );
    report(
        &format!("{what}, in line"),
        all.iter().map(|c| c.1).collect(),
    );
    println!(
        "{what}: {} of {many} answered",
        all.iter().filter(|c| c.2).count()
    );
    Ok(())
}

async fn named(server: &Server, workspace: &str, agent: &str, n: usize) -> Result<String, Failure> {
    let new = NewSession {
        workspace,
        agent,
        key: Some(&format!("{agent}{n}")),
        kind: SessionKind::AlwaysOn,
        owner: "ana",
        title: "t",
        version: 0,
    };
    Ok(server.sessions.create(&new).await?)
}

/// One workspace has a hundred thousand wake-ups to work off.
async fn flood(server: &Server) -> Result<(), Failure> {
    let topic = Topic::new("t")?;
    for n in 0..LISTENERS {
        let session = named(server, "flood", "quick", n).await?;
        let new = NewTrigger {
            workspace: "flood",
            target: TriggerTarget::AlwaysOnAgent(&session),
            when: When::Topic(&topic),
            message: "",
            by: "ana",
        };
        server.triggers.add(&new).await??;
    }
    let mut took = Vec::new();
    for n in 0..EVENTS {
        let id = n.to_string();
        let begun = Instant::now();
        let event = NewEvent {
            topic: &topic,
            id: &id,
            body: "{}",
            person: None,
        };
        let published = server.events.publish("flood", &event).await?;
        assert!(matches!(published, PublishResult::Delivered(..)));
        took.push(begun.elapsed());
    }
    report("an event to 1000 agents", took);
    Ok(())
}

async fn lose_a_server(left: &Server, db: &Db, url: &str) -> Result<(), Failure> {
    let lost = tokio::runtime::Runtime::new()?;
    let its_url = url.to_owned();
    let second = lost.spawn(async move { server(&its_url).await }).await??;
    for n in 0..LONG {
        let workspace = format!("long{n}");
        let session = named(left, &workspace, "long", n).await?;
        left.sessions
            .send(&workspace, &session, &words("go"), None)
            .await?;
    }
    sleep(Duration::from_secs(8)).await;
    let held: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE server = $1 AND state = 'running'")
            .bind(second.runtime.server())
            .fetch_one(db.pool())
            .await?;
    let name = second.runtime.server().to_owned();
    lost.shutdown_background();
    let begun = Instant::now();
    loop {
        let held: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM tasks WHERE server = $1 AND state = 'running'",
        )
        .bind(&name)
        .fetch_one(db.pool())
        .await?;
        if held == 0 {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    println!(
        "a server was killed with {held} turns: all taken over after {:.1?}",
        begun.elapsed()
    );
    let unfinished = "SELECT COUNT(*) FROM tasks WHERE workspace LIKE 'long%' AND state IN ('queued', 'running')";
    while number(db, unfinished).await? > 0 {
        sleep(Duration::from_millis(200)).await;
    }
    let done = "SELECT COUNT(*) FROM tasks WHERE workspace LIKE 'long%' AND state = 'done'";
    let twice = "SELECT COUNT(*) FROM (SELECT session_id FROM messages WHERE role = 'assistant' AND session_id IN (SELECT id FROM sessions WHERE agent = 'long') GROUP BY session_id HAVING COUNT(*) <> 3) x";
    println!(
        "{} of {LONG} finished, {} with a step lost or doubled",
        number(db, done).await?,
        number(db, twice).await?
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Failure> {
    let url = std::env::args()
        .nth(1)
        .ok_or("give the url of an empty database")?;
    let db = Db::connect(&url).await?;
    let first = server(&url).await?;
    sleep(Duration::from_secs(2)).await;
    rate(&db, "nothing to do", Duration::from_secs(15)).await?;
    sleepers(&db).await?;
    rate(
        &db,
        "100,000 asleep and 10,000 waiting",
        Duration::from_secs(15),
    )
    .await?;

    let (talk, busy) = tokio::join!(
        chats(
            &first,
            "1000 chats within 10 s",
            CHATS,
            Duration::from_secs(10)
        ),
        async {
            sleep(Duration::from_secs(12)).await;
            rate(&db, "600 live at once", Duration::from_secs(5)).await
        }
    );
    talk?;
    busy?;

    flood(&first).await?;
    let begun = Instant::now();
    chats(
        &first,
        "50 chats during the flood",
        50,
        Duration::from_secs(5),
    )
    .await?;
    let left = "SELECT COUNT(*) FROM wakes WHERE taken_ms = 0 AND due_ms < 4000000000000";
    while number(&db, left).await? > 0 {
        sleep(Duration::from_millis(200)).await;
    }
    println!(
        "the flood of {} wake-ups was worked off after {:.0?}",
        LISTENERS * EVENTS,
        begun.elapsed()
    );

    lose_a_server(&first, &db, &url).await?;
    first.runtime.close().await;
    Ok(())
}
