//! What an agent does in its session: answers, uses tools, asks first, wakes up, remembers, and keeps to its limits.
#![allow(clippy::expect_used)]

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use loamz_agents_kernel::{
    Answer, Approval, Cause, ModelRequest, Recovery, Role, Rules, Tool, ToolError, ToolSpec,
    TurnLimits, WakeMe, WriteNotes,
};
use loamz_agents_runtime::{Seen, State};
use loamz_agents_stores::{BudgetWindow, Budgets, Decision, Sent, SessionKind, When};
use serde_json::{Value, json};
use tokio::{
    sync::Barrier,
    time::{Instant, sleep},
};

use crate::{
    stage::{Doer, Reply, Script, Stage, newest, text, words},
    tasks::run_sql,
};

/// Calls these tools once, then tells what the last of them said.
fn uses(calls: Vec<(&'static str, &'static str)>) -> impl Fn(&ModelRequest) -> Reply {
    move |request| match newest(request) {
        m if m.role == Role::Tool => text(format!("it said {}", m.text)),
        _ => Reply::Calls(calls.clone()),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_is_answered_shown_as_it_comes_and_counted() {
    let stage = Stage::new(Script::new(|r| {
        text(format!("you said {}", newest(r).text))
    }))
    .await;
    let chat = stage.chat().await;
    let live = stage.lives.of(&chat);
    live.at(0, 0);
    let mut watch = live.watch(0);
    stage.say(&chat, "m1", "héllo").await;
    assert_eq!(stage.rest(&chat).await.0, State::Done);
    assert_eq!(
        stage.story(&chat).await,
        ["message: héllo", "assistant: you said héllo"]
    );
    let mut kinds = Vec::new();
    while kinds.last() != Some(&"run.completed") {
        let Seen::Parts(parts) = watch.next().await else {
            panic!("nothing is gone")
        };
        kinds.extend(parts.iter().map(|p| p.kind));
    }
    assert_eq!(
        kinds,
        [
            "message.taken",
            "run.started",
            "message.delta",
            "run.completed"
        ]
    );
    let used = Budgets::new(stage.db.clone()).usage("w1").await;
    assert_eq!(used.expect("usage")[0].used, 110);

    // The same message again changes nothing, and nobody else can write here.
    let person = Some(("ana", stage.runtime.server()));
    let message = words("m1", "héllo");
    let again = stage.sessions.send("w1", &chat, &message, person);
    let first = stage.said(&chat).await[0].id.clone();
    assert_eq!(again.await.expect("send"), Sent::Already(first));
    for (workspace, who) in [("w1", "bo"), ("w2", "ana")] {
        let sent = stage
            .sessions
            .send(workspace, &chat, &words("m2", "x"), Some((who, "s")))
            .await;
        assert_eq!(sent.expect("send"), Sent::NoSession);
    }
    stage.runtime.close().await;
}

/// Answers only when all who are expected have come: one call after the other would never end.
struct Look(Arc<Barrier>);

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
        self.0.wait().await;
        Ok("seen".to_owned().into())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_said_while_it_works_is_answered_too() {
    // Two calls side by side, and this test, which comes once the second message is sent.
    let all = Arc::new(Barrier::new(3));
    let script = Script::new(|r| match newest(r).text.as_str() {
        "first" => Reply::Calls(vec![("a", "look"), ("b", "look")]),
        other => text(format!("to {other}")),
    })
    .tool(Arc::new(Look(all.clone())));
    let stage = Stage::new(script).await;
    let chat = stage.chat().await;
    stage.say(&chat, "m1", "first").await;
    while stage.story(&chat).await.len() < 2 {
        sleep(Duration::from_millis(5)).await;
    }
    stage.say(&chat, "m2", "second").await;
    all.wait().await;
    assert_eq!(stage.rest(&chat).await.0, State::Done);
    // The answers stand right behind the calls, and the second message was seen with them.
    assert_eq!(
        stage.story(&chat).await,
        [
            "message: first",
            "assistant: look+look",
            "tool: seen",
            "tool: seen",
            "message: second",
            "assistant: to second"
        ]
    );
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_person_agrees_to_exactly_what_will_run() {
    let pay = Doer::new("pay", Recovery::Ask, Approval::Always);
    let script = Script::new(|r| match newest(r).text.as_str() {
        "pay them" => Reply::Calls(vec![("a", "pay")]),
        other => text(format!("to {other}")),
    });
    let stage = Stage::new(script.tool(pay.clone())).await;
    let chat = stage.chat().await;
    stage.say(&chat, "m1", "pay them").await;
    assert_eq!(stage.rest(&chat).await.0, State::Waiting);
    assert!(pay.made().is_empty());

    // Meanwhile one can talk; the model is told that the call waits.
    stage.say(&chat, "m2", "thanks").await;
    assert_eq!(stage.rest(&chat).await.0, State::Waiting);
    let asked = stage.model.asked.lock().expect("lock").last().cloned();
    assert!(
        asked
            .expect("asked")
            .messages
            .iter()
            .any(|m| m.role == Role::Tool && m.text.contains("waits until a person decides"))
    );

    // The tool is not what it was when the question was asked: the question is asked again.
    pay.rules.lock().expect("lock").recovery = Recovery::Check;
    let waits = stage.sessions.waiting("w1", None).await.expect("waiting");
    assert_eq!(stage.decide(true).await, "Run pay?");
    assert_eq!(stage.rest(&chat).await.0, State::Waiting);
    assert!(pay.made().is_empty());
    let late = stage
        .sessions
        .decide("w1", &waits[0].id, "ana", true, "s")
        .await;
    assert_eq!(late.expect("decide"), Decision::Already);
    let stranger = stage.sessions.waiting("w1", None).await.expect("waiting");
    let stranger = stage
        .sessions
        .decide("w1", &stranger[0].id, "bo", true, "s")
        .await;
    assert_eq!(stranger.expect("decide"), Decision::NotFound);

    stage.decide(true).await;
    assert_eq!(stage.rest(&chat).await.0, State::Done);
    assert_eq!(pay.made().len(), 1);
    let story = stage.story(&chat).await;
    assert_eq!(
        story[4..],
        [
            "tool: done",
            "assistant: to [The answer to your earlier call of pay]\ndone"
        ]
    );
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_a_person_refuses_does_not_run() {
    let pay = Doer::new("pay", Recovery::Ask, Approval::ByPolicy);
    let mut script = Script::new(uses(vec![("a", "pay")])).tool(pay.clone());
    script.ask_first = true;
    let stage = Stage::new(script).await;
    let chat = stage.chat().await;
    stage.say(&chat, "m1", "pay them").await;
    assert_eq!(stage.rest(&chat).await.0, State::Waiting);
    stage.decide(false).await;
    assert_eq!(stage.rest(&chat).await.0, State::Done);
    assert!(pay.made().is_empty());
    assert_eq!(
        stage.story(&chat).await.last().expect("said"),
        "assistant: it said Error: A person decided that this must not run."
    );
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_keeps_what_was_said_and_nothing_more_runs() {
    let stage = Stage::new(Script::new(|r| match newest(r).text.as_str() {
        "talk" => Reply::Hangs("so far"),
        other => text(format!("to {other}")),
    }))
    .await;
    let chat = stage.chat().await;
    stage.say(&chat, "m1", "talk").await;
    let mut watch = stage.lives.of(&chat).watch(0);
    while !matches!(watch.next().await, Seen::Parts(p) if p.iter().any(|p| p.kind == "message.delta"))
    {
    }
    let task = sqlx::query_scalar::<_, String>("SELECT id FROM tasks WHERE line = $1")
        .bind(&chat)
        .fetch_one(stage.db.pool())
        .await
        .expect("task");
    stage.runtime.stop("w1", &task).await.expect("stop");
    assert_eq!(stage.rest(&chat).await.0, State::Stopped);
    stage.say(&chat, "m2", "go on").await;
    assert_eq!(stage.rest(&chat).await.0, State::Done);
    assert_eq!(
        stage.story(&chat).await,
        [
            "message: talk",
            "assistant: so far",
            "message: go on",
            "assistant: to go on"
        ]
    );
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_turn_goes_on_for_ever() {
    // A model that never finishes, one that always wants another tool, and one that fails.
    let script = |brain: fn(&ModelRequest) -> Reply| {
        let mut script =
            Script::new(brain).tool(Doer::new("look", Recovery::Retry, Approval::Never));
        script.time = Duration::from_millis(300);
        script.limits = TurnLimits {
            max_calls: 3,
            ..TurnLimits::default()
        };
        script
    };
    for (brain, why) in [
        (
            (|_| Reply::Hangs("so far")) as fn(&ModelRequest) -> Reply,
            "longer than its time limit",
        ),
        (|_| Reply::Calls(vec![("a", "look")]), "used all the steps"),
        (|_| Reply::Fails, "no"),
    ] {
        let stage = Stage::new(script(brain)).await;
        let chat = stage.chat().await;
        stage.say(&chat, "m1", "go").await;
        let (ended, reason) = stage.rest(&chat).await;
        assert_eq!(ended, State::Failed);
        assert!(reason.contains(why), "{reason}");
        stage.runtime.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_budget_holds_also_for_what_is_under_way() {
    let stage = Stage::new(Script::new(|_| text("yes"))).await;
    let budgets = Budgets::new(stage.db.clone());
    let limit = |tokens| budgets.set("w1", "ana", BudgetWindow::Week, Some(tokens));
    limit(50_000).await.expect("limit");
    let chat = stage.chat().await;
    stage.say(&chat, "m1", "go").await;
    assert_eq!(stage.rest(&chat).await.0, State::Done);

    // Enough for what was used, not for what another call may cost.
    limit(1000).await.expect("limit");
    stage.say(&chat, "m2", "and now").await;
    let (ended, reason) = stage.rest(&chat).await;
    assert_eq!(ended, State::Failed);
    assert!(reason.contains("7-day token limit"), "{reason}");
    assert_eq!(stage.model.asked.lock().expect("lock").len(), 1);
    stage.runtime.close().await;
}

/// What woke the agent so far.
async fn causes(stage: &Stage, session: &str) -> Vec<Cause> {
    let said = stage.said(session).await;
    let causes = said.iter().map(|e| e.cause);
    causes.filter(|c| *c != Cause::Agent).collect()
}

async fn woken(stage: &Stage, session: &str, times: usize) {
    let begun = Instant::now();
    while causes(stage, session).await.len() < times {
        assert!(begun.elapsed() < Duration::from_secs(5), "it sleeps on");
        sleep(Duration::from_millis(10)).await;
    }
    stage.rest(session).await;
}

/// What it waits for has come, long ago.
async fn time_passes(stage: &Stage) {
    run_sql(
        &stage.db,
        "UPDATE wakes SET due_ms = 1000, origin = 'old/' || id WHERE taken_ms = 0",
    )
    .await;
    run_sql(
        &stage.db,
        "UPDATE tasks SET due_ms = 1000 WHERE state = 'queued'",
    )
    .await;
}

async fn number(stage: &Stage, sql: &'static str) -> i64 {
    let row = sqlx::query_scalar(sql).fetch_one(stage.db.pool()).await;
    row.expect("a number")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_event_wakes_once_and_the_agent_can_ask_to_be_woken_again() {
    let script = Script::new(|r| match newest(r).text.as_str() {
        m if m.contains("stock changed") => {
            Reply::Call("write_notes", json!({"notes": "stock is low"}))
        }
        "Written down." => {
            Reply::Call("wake_me", json!({"in_minutes": 5, "message": "look again"}))
        }
        _ => text("ok"),
    });
    let script = script.tool(Arc::new(WakeMe)).tool(Arc::new(WriteNotes));
    let stage = Stage::new(script).await;
    let named = stage.session(SessionKind::Named, Some("main")).await;
    assert_eq!(
        stage.session(SessionKind::Named, Some("main")).await,
        named,
        "one for each key"
    );
    let sessions = &stage.sessions;
    let listens = sessions.add_trigger("w1", &named, When::Topic("orders"), "", "ana");
    listens.await.expect("sql").expect("trigger");
    for (workspace, topic, event, new) in [
        ("w1", "orders", "e1", true),
        ("w1", "orders", "e1", false),
        ("w1", "weather", "e2", true),
        ("w2", "orders", "e3", true),
    ] {
        let published = sessions.publish(workspace, topic, event, "stock changed");
        let sent = published.await.expect("publish");
        assert_eq!(matches!(sent, Sent::Accepted(_)), new, "{topic} {event}");
    }
    woken(&stage, &named, 1).await;
    // It sleeps until the time it asked for.
    assert_eq!(causes(&stage, &named).await, [Cause::Event]);
    let waits = "SELECT due_ms - created_ms FROM tasks WHERE state = 'queued'";
    assert!(number(&stage, waits).await > 4 * 60 * 1000);
    time_passes(&stage).await;
    woken(&stage, &named, 2).await;
    assert_eq!(causes(&stage, &named).await, [Cause::Event, Cause::Timer]);
    let last = stage.model.asked.lock().expect("lock").last().cloned();
    let last = last.expect("asked").messages;
    assert_eq!(last[1].text, "# Your notes\nstock is low");
    assert!(last[last.len() - 1].text.ends_with("look again"));
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_schedule_wakes_it_every_time_but_not_for_the_times_it_missed() {
    let stage = Stage::new(Script::new(|_| text("ok"))).await;
    let named = stage.session(SessionKind::Named, None).await;
    let sessions = &stage.sessions;
    let daily = |cron| When::Schedule {
        cron,
        zone: "Asia/Kolkata",
    };
    let bad = sessions.add_trigger("w1", &named, daily("at nine"), "", "ana");
    assert!(bad.await.expect("sql").is_err());
    let chat = stage.chat().await;
    let chats = sessions.add_trigger("w1", &chat, daily("0 9 * * *"), "", "ana");
    assert!(
        chats.await.expect("sql").is_err(),
        "nobody is there to sign in"
    );
    let trigger = sessions.add_trigger("w1", &named, daily("0 9 * * *"), "Morning round", "ana");
    let trigger = trigger.await.expect("sql").expect("trigger");

    let next = "SELECT due_ms FROM wakes WHERE taken_ms = 0";
    let due = number(&stage, next).await;
    time_passes(&stage).await;
    woken(&stage, &named, 1).await;
    assert_eq!(
        stage.story(&named).await,
        ["schedule: Morning round", "assistant: ok"]
    );
    assert_eq!(number(&stage, next).await, due);

    let gone = sessions.remove_trigger("w1", &trigger, "ana").await;
    assert!(gone.expect("remove"));
    let left = "SELECT COUNT(*) FROM wakes WHERE taken_ms = 0";
    assert_eq!(number(&stage, left).await, 0);
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_the_model_thought_goes_back_to_it_until_the_answer_is_summed_up() {
    let mut script = Script::new(|r| match newest(r).text.as_str() {
        _ if r.messages[0].text.contains("You keep the memory") => text("They talked."),
        "think" => Reply::Thinks("hm"),
        _ => text("word ".repeat(100)),
    });
    script.limits.context_tokens = 1500;
    let stage = Stage::new(script).await;
    let chat = stage.chat().await;
    let originals = || {
        let asked = stage.model.asked.lock().expect("lock");
        let shown = &asked.last().expect("asked").messages;
        shown.iter().filter(|m| m.original.is_some()).count()
    };
    stage.say(&chat, "m0", "think").await;
    stage.rest(&chat).await;
    stage.say(&chat, "m1", "go on").await;
    stage.rest(&chat).await;
    assert_eq!(originals(), 1);
    let cached = "SELECT CAST(SUM(cached_tokens) AS BIGINT) FROM tasks";
    assert_eq!(number(&stage, cached).await, 80);
    let cached = "SELECT CAST(SUM(cached_tokens) AS BIGINT) FROM token_usage";
    assert_eq!(number(&stage, cached).await, 80);
    for i in 2..8 {
        let said = "talk ".repeat(50);
        stage.say(&chat, &format!("m{i}"), &said).await;
        stage.rest(&chat).await;
    }
    assert_eq!(originals(), 0);
    let kept = "SELECT COUNT(*) FROM messages WHERE original <> ''";
    assert_eq!(number(&stage, kept).await, 0);
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_long_conversation_is_summed_up_and_an_old_question_still_runs_exactly() {
    let pay = Doer::acting(
        "pay",
        Recovery::Ask,
        Approval::Always,
        Duration::ZERO,
        |_, arguments| Ok(format!("paid {}", arguments["for"]).into()),
    );
    let mut script = Script::new(|r| match newest(r).text.as_str() {
        "pay them" => Reply::Calls(vec![("a", "pay")]),
        _ if r.messages[0].text.contains("You keep the memory") => text("They talked."),
        _ => text("word ".repeat(100)),
    })
    .tool(pay.clone());
    script.limits.context_tokens = 1500;
    let stage = Stage::new(script).await;
    let chat = stage.chat().await;
    stage.say(&chat, "m0", "pay them").await;
    stage.rest(&chat).await;
    for i in 0..8 {
        stage
            .say(&chat, &format!("m{}", i + 1), &"talk ".repeat(50))
            .await;
        assert_eq!(stage.rest(&chat).await.0, State::Waiting);
    }
    let shown = stage.model.asked.lock().expect("lock").last().cloned();
    let shown = shown.expect("asked").messages;
    assert!(
        shown[1]
            .text
            .starts_with("# What happened before\nThey talked.")
    );
    assert!(shown.len() < 12, "{} messages", shown.len());
    // Everything that was said is still there, and the question is the one that was asked.
    assert_eq!(stage.said(&chat).await.len(), 2 + 16);
    stage.decide(true).await;
    assert_eq!(stage.rest(&chat).await.0, State::Done);
    assert!(
        stage
            .story(&chat)
            .await
            .iter()
            .any(|s| s == "tool: paid \"a\"")
    );
    stage.runtime.close().await;
}
