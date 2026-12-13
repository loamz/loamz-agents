//! What an agent still knows of a conversation that has become too long to be shown.
#![allow(clippy::expect_used)]

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use loamz_agents_kernel::{Approval, ModelRequest, Recovery};
use loamz_agents_runtime::State;

use crate::{
    sessions::number,
    stage::{Doer, Reply, Script, Stage, newest, text},
};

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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_model_that_will_not_write_the_memory_again_does_not_lose_it() {
    let shorter = |r: &ModelRequest| r.messages[0].text.contains("They have become too long");
    let notes = AtomicUsize::new(0);
    let mut script = Script::new(move |r| match r {
        _ if shorter(r) => text("Existing information: no changes."),
        _ if r.messages[0].text.contains("You keep the memory") => {
            let n = notes.fetch_add(1, Ordering::Relaxed);
            text(format!("Order {n} {}", "is on its way. ".repeat(45)))
        }
        _ => text("word ".repeat(100)),
    });
    script.limits.context_tokens = 1500;
    let stage = Stage::new(script).await;
    let chat = stage.chat().await;
    let asked = || {
        let asked = stage.model.asked.lock().expect("lock");
        asked.iter().filter(|r| shorter(r)).count()
    };
    for i in 0..40 {
        stage
            .say(&chat, &format!("m{i}"), &"talk ".repeat(50))
            .await;
        stage.rest(&chat).await;
        if asked() > 0 {
            break;
        }
    }
    assert_eq!(asked(), 1);
    let shown = stage.model.asked.lock().expect("lock").last().cloned();
    let memory = &shown.expect("asked").messages[1].text;
    assert!(memory.contains("Order 0 ") && !memory.contains("no changes"));
    stage.runtime.close().await;
}
