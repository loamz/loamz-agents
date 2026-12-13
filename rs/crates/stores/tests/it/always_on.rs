//! Always-on agents on a real database: they ask each other and the answer comes back, a failure is answered too, and one that is
//! switched off waits until it is switched on.
#![allow(clippy::expect_used)]

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use loamz_agents_kernel::{AgentRequest, Answer, Approval, ModelRequest, Recovery, Role};
use loamz_agents_runtime::State;
use loamz_agents_stores::{AlwaysOnChange, SessionKind};
use serde_json::json;
use tokio::time::{Instant, sleep};

use crate::{
    sessions::number,
    stage::{Doer, Reply, Script, Stage, newest, text},
};

/// Asks the other agent what it is told to, answers a question with 4, and repeats the answer it gets back.
fn brain(request: &ModelRequest) -> Reply {
    let newest = newest(request);
    let said = newest.text.as_str();
    if newest.role == Role::Tool {
        return text("asked");
    }
    if said.contains("another agent asks you this") {
        return if said.contains("fail please") {
            Reply::Fails
        } else {
            text("4")
        };
    }
    if said.contains("the answer to what you asked") {
        let last = said.lines().last().unwrap_or_default();
        return text(format!("got: {last}"));
    }
    if said.starts_with("ask: ") {
        return Reply::Call("ask", json!({}));
    }
    text("ok")
}

/// A tool that asks the agent in `target` the question the conversation gave.
fn asking(target: &Arc<Mutex<String>>, question: &'static str) -> Arc<Doer> {
    let target = target.clone();
    Doer::acting(
        "ask",
        Recovery::RetrySameId,
        Approval::Never,
        Duration::ZERO,
        move |_, _| {
            let mut answer = Answer::from("asked".to_owned());
            answer.request = Some(AgentRequest {
                session: target.lock().expect("lock").clone(),
                text: question.to_owned(),
            });
            Ok(answer)
        },
    )
}

/// Waits until the session's conversation has a line that contains `wanted`.
async fn until_said(stage: &Stage, session: &str, wanted: &str) -> Vec<String> {
    let begun = Instant::now();
    loop {
        let story = stage.story(session).await;
        if story.iter().any(|line| line.contains(wanted)) {
            return story;
        }
        assert!(begun.elapsed() < Duration::from_secs(10), "{story:?}");
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_agent_asks_another_and_the_answer_comes_back_once() {
    let target = Arc::new(Mutex::new(String::new()));
    let stage = Stage::new(Script::new(brain).tool(asking(&target, "what is 2+2"))).await;
    let asker = stage.session(SessionKind::AlwaysOn, Some("asker")).await;
    let helper = stage.session(SessionKind::AlwaysOn, Some("helper")).await;
    *target.lock().expect("lock") = helper.clone();

    stage.say(&asker, "m1", "ask: the helper").await;
    let story = until_said(&stage, &asker, "got: 4").await;
    assert_eq!(story.last().expect("said"), "assistant: got: 4");
    let helper_story = stage.story(&helper).await;
    assert_eq!(
        helper_story,
        ["request: From an assistant:\nwhat is 2+2", "assistant: 4"]
    );

    // One question, one answer, one level deep.
    let requests =
        "SELECT COUNT(*) FROM wakes WHERE cause = 'request' AND hops = 1 AND answered_ms > 0";
    assert_eq!(number(&stage, requests).await, 1);
    let replies = "SELECT COUNT(*) FROM wakes WHERE cause = 'reply'";
    assert_eq!(number(&stage, replies).await, 1);
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_agent_that_cannot_answer_says_so_to_the_one_that_asked() {
    let target = Arc::new(Mutex::new(String::new()));
    let stage = Stage::new(Script::new(brain).tool(asking(&target, "fail please"))).await;
    let asker = stage.session(SessionKind::AlwaysOn, Some("asker")).await;
    let helper = stage.session(SessionKind::AlwaysOn, Some("helper")).await;
    *target.lock().expect("lock") = helper.clone();

    stage.say(&asker, "m1", "ask: the helper").await;
    let story = until_said(&stage, &asker, "could not answer").await;
    assert!(
        story
            .iter()
            .any(|line| line.starts_with("reply: an assistant could not answer")),
        "{story:?}"
    );
    assert_eq!(stage.rest(&helper).await.0, State::Failed);
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_question_to_an_agent_that_is_gone_is_answered_by_nobody_and_said_so() {
    let target = Arc::new(Mutex::new("nobody".to_owned()));
    let stage = Stage::new(Script::new(brain).tool(asking(&target, "hello?"))).await;
    let asker = stage.session(SessionKind::AlwaysOn, Some("asker")).await;
    stage.say(&asker, "m1", "ask: nobody").await;
    let story = until_said(&stage, &asker, "does not exist any more").await;
    assert!(
        story.iter().any(|line| line.starts_with("reply: ")),
        "{story:?}"
    );
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_switched_off_agent_keeps_what_comes_and_answers_when_switched_on() {
    let stage = Stage::new(Script::new(brain)).await;
    let agent = stage.session(SessionKind::AlwaysOn, Some("night")).await;
    let off = AlwaysOnChange {
        paused: Some(true),
        ..AlwaysOnChange::default()
    };
    let changed = stage
        .sessions
        .change_always_on("w1", &agent, &off, "ana")
        .await;
    assert!(changed.expect("change"));

    stage.say(&agent, "m1", "hello").await;
    sleep(Duration::from_millis(300)).await;
    assert!(stage.story(&agent).await.is_empty(), "it was woken");
    let waiting = "SELECT COUNT(*) FROM tasks WHERE state = 'queued' AND due_ms > 4000000000000";
    assert_eq!(number(&stage, waiting).await, 1);

    let on = AlwaysOnChange {
        paused: Some(false),
        ..AlwaysOnChange::default()
    };
    let changed = stage
        .sessions
        .change_always_on("w1", &agent, &on, "ana")
        .await;
    assert!(changed.expect("change"));
    assert_eq!(stage.rest(&agent).await.0, State::Done);
    assert_eq!(
        stage.story(&agent).await,
        ["message: hello", "assistant: ok"]
    );
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_owner_decides_what_their_always_on_agent_asks() {
    let pay = Doer::new("pay", Recovery::Ask, Approval::Always);
    let script = Script::new(|request: &ModelRequest| match newest(request).role {
        Role::Tool => text("paid"),
        _ => Reply::Calls(vec![("a", "pay")]),
    });
    let stage = Stage::new(script.tool(pay.clone())).await;
    let agent = stage.session(SessionKind::AlwaysOn, Some("payer")).await;
    stage.say(&agent, "m1", "pay the bill").await;
    assert_eq!(stage.rest(&agent).await.0, State::Waiting);
    let waiting = stage.waiting().await;
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert_eq!(stage.decide(true).await, "Run pay?");
    assert_eq!(stage.rest(&agent).await.0, State::Done);
    assert_eq!(pay.made().len(), 1);
    stage.runtime.close().await;
}
