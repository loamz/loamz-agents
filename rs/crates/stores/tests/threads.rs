//! Conversations on a real database, and that one person's cannot be reached as another's.
#![allow(clippy::expect_used)]

use loamz_agents_kernel::{Role, Usage};
use loamz_agents_stores::{Busy, Db, Finished, Threads};

async fn threads() -> Threads {
    let dir = std::env::temp_dir().join(format!("loamz-agents-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let file = dir.join(format!("{}.db", uuid_like()));
    Threads::new(
        Db::connect(&format!("sqlite:{}?mode=rwc", file.display()))
            .await
            .expect("connect"),
    )
}

fn uuid_like() -> String {
    format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos()
    )
}

#[tokio::test]
async fn a_run_keeps_what_was_asked_and_what_was_answered() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "").await.expect("create");
    let start = t
        .begin_run("w1", "ana", &thread.id, "What is 2+2?", "m")
        .await
        .expect("db")
        .expect("opened");
    assert_eq!(start.history.len(), 1);
    t.finish_run(
        &thread.id,
        &start.run_id,
        Finished::Completed {
            text: "4",
            usage: Usage {
                input_tokens: 5,
                output_tokens: 1,
            },
        },
    )
    .await
    .expect("finish");
    let messages = t
        .messages("w1", "ana", &thread.id)
        .await
        .expect("db")
        .expect("theirs");
    assert_eq!(
        messages
            .iter()
            .map(|m| (m.role, m.text.as_str()))
            .collect::<Vec<_>>(),
        vec![(Role::User, "What is 2+2?"), (Role::Assistant, "4")]
    );
    let again = t
        .begin_run("w1", "ana", &thread.id, "And 3+3?", "m")
        .await
        .expect("db")
        .expect("opened");
    assert_eq!(
        again.history.len(),
        3,
        "the model is given the whole conversation"
    );
    assert_eq!(
        t.get("w1", "ana", &thread.id)
            .await
            .expect("db")
            .expect("theirs")
            .title,
        "What is 2+2?"
    );
}

#[tokio::test]
async fn another_person_or_workspace_finds_nothing() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "mine").await.expect("create");
    assert!(t.get("w1", "bob", &thread.id).await.expect("db").is_none());
    assert!(t.get("w2", "ana", &thread.id).await.expect("db").is_none());
    assert!(
        t.messages("w1", "bob", &thread.id)
            .await
            .expect("db")
            .is_none()
    );
    assert!(t.list("w1", "bob").await.expect("db").is_empty());
    assert_eq!(
        t.begin_run("w1", "bob", &thread.id, "hi", "m")
            .await
            .expect("db")
            .expect_err("refused"),
        Busy::NoSuchThread
    );
}

#[tokio::test]
async fn a_thread_takes_one_run_at_a_time() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "").await.expect("create");
    let first = t
        .begin_run("w1", "ana", &thread.id, "one", "m")
        .await
        .expect("db")
        .expect("opened");
    assert_eq!(
        t.begin_run("w1", "ana", &thread.id, "two", "m")
            .await
            .expect("db")
            .expect_err("busy"),
        Busy::Running
    );
    t.finish_run(&thread.id, &first.run_id, Finished::Failed { reason: "no" })
        .await
        .expect("finish");
    assert!(
        t.begin_run("w1", "ana", &thread.id, "two", "m")
            .await
            .expect("db")
            .is_ok()
    );
}
