//! Conversations on a real database, and that one person's cannot be reached as another's.
#![allow(
    clippy::expect_used,
    clippy::type_complexity,
    clippy::unnecessary_wraps,
    clippy::must_use_candidate,
    clippy::doc_markdown,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::unnecessary_literal_bound
)]

use loamz_agents_kernel::{Message, Role, ToolCall, Usage};
use loamz_agents_stores::{Agents, Busy, Db, Finished, NewVersion, RunAgent, Saved, Threads};
use serde_json::json;

async fn db() -> Db {
    let dir = std::env::temp_dir().join(format!("loamz-agents-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let file = dir.join(format!("{nanos:x}.db"));
    Db::connect(&format!("sqlite:{}?mode=rwc", file.display()))
        .await
        .expect("connect")
}

async fn threads() -> Threads {
    Threads::new(db().await)
}

fn plain() -> RunAgent {
    RunAgent::default()
}

fn answer(text: &str) -> Vec<Message> {
    vec![Message::assistant(text, vec![])]
}

#[tokio::test]
async fn a_run_keeps_what_was_asked_and_what_was_answered() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "", "").await.expect("create");
    let start = t
        .begin_run("w1", "ana", &thread.id, "What is 2+2?", "m", &plain())
        .await
        .expect("db")
        .expect("opened");
    assert_eq!(start.history.len(), 1);
    t.finish_run(
        &thread.id,
        &start.run_id,
        Finished::Completed {
            transcript: &answer("4"),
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
        .begin_run("w1", "ana", &thread.id, "And 3+3?", "m", &plain())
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
async fn tool_calls_and_their_answers_are_kept_in_order_and_given_back_to_the_model() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "", "").await.expect("create");
    let start = t
        .begin_run("w1", "ana", &thread.id, "sum?", "m", &plain())
        .await
        .expect("db")
        .expect("opened");
    let call = ToolCall {
        id: "c1".into(),
        name: "add".into(),
        arguments: json!({"a": 1, "b": 2}),
    };
    let transcript = vec![
        Message::assistant("", vec![call.clone()]),
        Message::tool("c1", "3"),
        Message::assistant("It is 3.", vec![]),
    ];
    t.finish_run(
        &thread.id,
        &start.run_id,
        Finished::Completed {
            transcript: &transcript,
            usage: Usage::default(),
        },
    )
    .await
    .expect("finish");
    let next = t
        .begin_run("w1", "ana", &thread.id, "thanks", "m", &plain())
        .await
        .expect("db")
        .expect("opened");
    assert_eq!(next.history[1], Message::assistant("", vec![call]));
    assert_eq!(next.history[2], Message::tool("c1", "3"));
    assert_eq!(next.history.len(), 5);
}

#[tokio::test]
async fn another_person_or_workspace_finds_nothing() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "mine", "").await.expect("create");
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
        t.begin_run("w1", "bob", &thread.id, "hi", "m", &plain())
            .await
            .expect("db")
            .expect_err("refused"),
        Busy::NoSuchThread
    );
}

#[tokio::test]
async fn a_thread_takes_one_run_at_a_time() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "", "").await.expect("create");
    let first = t
        .begin_run("w1", "ana", &thread.id, "one", "m", &plain())
        .await
        .expect("db")
        .expect("opened");
    assert_eq!(
        t.begin_run("w1", "ana", &thread.id, "two", "m", &plain())
            .await
            .expect("db")
            .expect_err("busy"),
        Busy::Running
    );
    t.finish_run(&thread.id, &first.run_id, Finished::Failed { reason: "no" })
        .await
        .expect("finish");
    assert!(
        t.begin_run("w1", "ana", &thread.id, "two", "m", &plain())
            .await
            .expect("db")
            .is_ok()
    );
}

fn definition<'a>(
    instructions: &'a str,
    tools: &'a [String],
    catalogs: &'a [String],
) -> NewVersion<'a> {
    NewVersion {
        instructions,
        tools,
        catalogs,
    }
}

#[tokio::test]
async fn an_agent_has_versions_that_never_change_and_one_is_published() {
    let agents = Agents::new(db().await);
    let none: Vec<String> = vec![];
    let tools = vec!["query".to_owned()];
    let Saved::Done(agent) = agents
        .create("w1", "ana", "analyst", &definition("v1", &tools, &none))
        .await
        .expect("create")
    else {
        panic!("taken")
    };
    assert_eq!((agent.latest_version, agent.published_version), (1, 0));
    // Not published: another person does not see it.
    assert!(agents.list("w1", "bob").await.expect("list").is_empty());
    assert_eq!(agents.list("w1", "ana").await.expect("list").len(), 1);
    let v2 = agents
        .add_version(&agent, &definition("v2", &tools, &none), "ana")
        .await
        .expect("v2");
    assert_eq!(v2, 2);
    agents.publish(&agent.id, 1).await.expect("publish");
    assert_eq!(
        agents.list("w1", "bob").await.expect("list").len(),
        1,
        "published: the workspace sees it"
    );
    assert_eq!(
        agents
            .version(&agent.id, 1)
            .await
            .expect("v")
            .expect("some")
            .instructions,
        "v1"
    );
    assert_eq!(
        agents
            .version(&agent.id, 2)
            .await
            .expect("v")
            .expect("some")
            .tools,
        tools
    );
    assert_eq!(agents.versions(&agent.id).await.expect("vs").len(), 2);
    agents.publish(&agent.id, 0).await.expect("unpublish");
    assert!(agents.list("w1", "bob").await.expect("list").is_empty());
}

#[tokio::test]
async fn a_name_is_taken_once_per_workspace_and_agents_do_not_cross_workspaces() {
    let agents = Agents::new(db().await);
    let none: Vec<String> = vec![];
    let made = agents
        .create("w1", "ana", "analyst", &definition("x", &none, &none))
        .await
        .expect("create");
    assert!(matches!(made, Saved::Done(_)));
    assert_eq!(
        agents
            .create("w1", "bob", "analyst", &definition("x", &none, &none))
            .await
            .expect("create"),
        Saved::NameTaken
    );
    let Saved::Done(other) = agents
        .create("w2", "bob", "analyst", &definition("x", &none, &none))
        .await
        .expect("create")
    else {
        panic!("taken")
    };
    assert!(
        agents.get("w1", &other.id).await.expect("get").is_none(),
        "a workspace cannot reach another's agent by id"
    );
}
