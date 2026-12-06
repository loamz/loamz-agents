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
use loamz_agents_stores::{
    Agents, Audit, Busy, Db, Finished, NewVersion, RunAgent, Saved, Threads,
};
use serde_json::json;

async fn db() -> Db {
    if let Ok(url) = std::env::var("LOAMZ_TEST_POSTGRES") {
        return Db::connect_scratch(&url).await.expect("connect");
    }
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
        "w1",
        "ana",
        &thread.id,
        &start.run_id,
        Finished::Completed {
            transcript: &answer("4"),
            usage: Usage {
                input_tokens: 5,
                output_tokens: 1,
            },
        },
        "{}",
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
        "w1",
        "ana",
        &thread.id,
        &start.run_id,
        Finished::Completed {
            transcript: &transcript,
            usage: Usage::default(),
        },
        "{}",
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
    t.finish_run(
        "w1",
        "ana",
        &thread.id,
        &first.run_id,
        Finished::Failed { reason: "no" },
        "{}",
    )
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
        knowledge: &[],
        skills: &[],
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
    agents.publish(&agent, 1, "ana").await.expect("publish");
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
    agents.publish(&agent, 0, "ana").await.expect("unpublish");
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

#[tokio::test]
async fn a_run_writes_its_events_in_order_and_only_its_person_can_read_them() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "", "").await.expect("create");
    let run = t
        .begin_run("w1", "ana", &thread.id, "hi", "m", &plain())
        .await
        .expect("db")
        .expect("opened");
    t.append_event(&run.run_id, "run.started", "{\"a\":1}")
        .await
        .expect("append");
    t.append_event(&run.run_id, "message.delta", "{\"text\":\"x\"}")
        .await
        .expect("append");
    t.finish_run(
        "w1",
        "ana",
        &thread.id,
        &run.run_id,
        Finished::Failed { reason: "no" },
        "{\"reason\":\"no\"}",
    )
    .await
    .expect("finish");
    let all = t
        .events_after("w1", "ana", &thread.id, &run.run_id, 0)
        .await
        .expect("db")
        .expect("theirs");
    assert_eq!(
        all.iter()
            .map(|e| (e.seq, e.kind.as_str()))
            .collect::<Vec<_>>(),
        vec![(1, "run.started"), (2, "message.delta"), (3, "run.failed")],
        "the end of the run is written with its state"
    );
    let rest = t
        .events_after("w1", "ana", &thread.id, &run.run_id, 2)
        .await
        .expect("db")
        .expect("theirs");
    assert_eq!(rest.len(), 1);
    assert!(
        t.events_after("w1", "bob", &thread.id, &run.run_id, 0)
            .await
            .expect("db")
            .is_none()
    );
    assert!(
        t.events_after("w2", "ana", &thread.id, &run.run_id, 0)
            .await
            .expect("db")
            .is_none()
    );
}

#[tokio::test]
async fn a_stop_is_a_flag_in_the_database_that_the_server_working_on_the_run_sees() {
    let t = threads().await;
    let thread = t.create("w1", "ana", "", "").await.expect("create");
    assert!(
        !t.request_stop("w1", "ana", &thread.id).await.expect("db"),
        "nothing is running"
    );
    let run = t
        .begin_run("w1", "ana", &thread.id, "hi", "m", &plain())
        .await
        .expect("db")
        .expect("opened");
    assert!(!t.heartbeat(&run.run_id).await.expect("db"));
    assert!(
        !t.request_stop("w1", "bob", &thread.id).await.expect("db"),
        "not bob's"
    );
    assert!(t.request_stop("w1", "ana", &thread.id).await.expect("db"));
    assert!(
        t.heartbeat(&run.run_id).await.expect("db"),
        "the flag is seen"
    );
}

#[tokio::test]
async fn every_change_is_in_the_audit_chain_and_a_changed_entry_shows() {
    let database = db().await;
    let (agents, threads, audit) = (
        Agents::new(database.clone()),
        Threads::new(database.clone()),
        Audit::new(database.clone()),
    );
    let none: Vec<String> = vec![];
    let Saved::Done(agent) = agents
        .create("w1", "ana", "a", &definition("x", &none, &none))
        .await
        .expect("create")
    else {
        panic!("taken")
    };
    agents
        .add_version(&agent, &definition("y", &none, &none), "ana")
        .await
        .expect("v2");
    agents.publish(&agent, 2, "ana").await.expect("publish");
    let thread = threads
        .create("w1", "ana", "", &agent.id)
        .await
        .expect("thread");
    let run = threads
        .begin_run("w1", "ana", &thread.id, "hi", "m", &plain())
        .await
        .expect("db")
        .expect("opened");
    threads
        .finish_run(
            "w1",
            "ana",
            &thread.id,
            &run.run_id,
            Finished::Failed { reason: "x" },
            "{}",
        )
        .await
        .expect("finish");
    agents.delete(&agent, "ana").await.expect("delete");
    let entries = audit.list("w1", 0, 100).await.expect("list");
    assert_eq!(
        entries
            .iter()
            .map(|e| e.action.as_str())
            .collect::<Vec<_>>(),
        [
            "agent.create",
            "agent.version",
            "agent.publish",
            "run.start",
            "run.fail",
            "agent.delete"
        ]
    );
    assert!(entries.iter().all(|e| e.actor == "ana"));
    assert_eq!(audit.verify("w1").await.expect("verify"), None);
    assert!(
        audit.list("w2", 0, 100).await.expect("list").is_empty(),
        "another workspace has its own chain"
    );
    sqlx::query("UPDATE audit SET actor = 'mallory' WHERE workspace = 'w1' AND seq = 3")
        .execute(database.pool())
        .await
        .expect("tamper");
    assert_eq!(audit.verify("w1").await.expect("verify"), Some(3));
}

fn wf_steps() -> Vec<String> {
    vec!["a".into(), "b".into()]
}

async fn workflow(
    db: &Db,
) -> (
    loamz_agents_stores::Workflows,
    loamz_agents_stores::Workflow,
) {
    let wf = loamz_agents_stores::Workflows::new(db.clone());
    let made = wf
        .create("w1", "ana", "report", "{\"steps\":[]}")
        .await
        .expect("create")
        .expect("name free");
    (wf, made)
}

#[tokio::test]
async fn a_step_is_taken_by_one_server_only_and_a_lost_one_goes_back_until_it_is_given_up_on() {
    let database = db().await;
    let (wf, w) = workflow(&database).await;
    let run_id = wf
        .start_run(&w, 1, "{}", &wf_steps(), "ana", "{}")
        .await
        .expect("start");
    assert!(
        wf.claim(&run_id, "a", 60_000).await.expect("claim"),
        "the first takes it"
    );
    assert!(
        !wf.claim(&run_id, "a", 60_000).await.expect("claim"),
        "the second does not"
    );
    // A lease that has run out puts the step back (a negative lease is one that ran out already).
    wf.extend(&run_id, "a", -1000).await.expect("extend");
    assert_eq!(wf.reclaim_expired().await.expect("reclaim"), 1);
    assert!(
        wf.claim(&run_id, "a", -1000).await.expect("claim"),
        "tried again: attempt 2"
    );
    assert_eq!(wf.reclaim_expired().await.expect("reclaim"), 1);
    assert!(
        wf.claim(&run_id, "a", -1000).await.expect("claim"),
        "attempt 3"
    );
    assert_eq!(wf.reclaim_expired().await.expect("reclaim"), 1);
    let steps = wf.steps(&run_id).await.expect("steps");
    let a = steps.iter().find(|s| s.step_id == "a").expect("a");
    assert_eq!(
        (a.state.as_str(), a.attempt),
        ("failed", 3),
        "three attempts, then given up on"
    );
}

#[tokio::test]
async fn an_approval_is_decided_once_by_someone_who_may_and_everything_is_audited() {
    let database = db().await;
    let (wf, w) = workflow(&database).await;
    let run_id = wf
        .start_run(&w, 1, "{}", &wf_steps(), "bob", "{}")
        .await
        .expect("start");
    let run = wf
        .run("w1", "bob", &run_id)
        .await
        .expect("run")
        .expect("bob started it");
    assert!(
        wf.run("w1", "ana", &run_id).await.expect("run").is_some(),
        "the workflow's owner sees it"
    );
    assert!(wf.run("w1", "carol", &run_id).await.expect("run").is_none());
    assert!(wf.run("w2", "bob", &run_id).await.expect("run").is_none());
    wf.claim(&run_id, "a", 60_000).await.expect("claim");
    wf.await_approval(&run, "a").await.expect("wait");
    assert_eq!(wf.waiting_for("w1", "ana").await.expect("w").len(), 1);
    assert_eq!(wf.waiting_for("w1", "bob").await.expect("w").len(), 1);
    assert!(wf.waiting_for("w1", "carol").await.expect("w").is_empty());
    assert!(
        wf.decide(&run, "a", "ana", true, "fine")
            .await
            .expect("decide")
    );
    assert!(
        !wf.decide(&run, "a", "bob", false, "late")
            .await
            .expect("decide"),
        "decided once"
    );
    let steps = wf.steps(&run_id).await.expect("steps");
    assert_eq!(
        (steps[0].state.as_str(), steps[0].decided_by.as_str()),
        ("succeeded", "ana")
    );
    wf.finish_run(&run, "failed").await.expect("finish");
    wf.finish_run(&run, "succeeded")
        .await
        .expect("finish again");
    assert!(wf.active_runs().await.expect("active").is_empty());
    let actions: Vec<String> = Audit::new(database.clone())
        .list("w1", 0, 100)
        .await
        .expect("audit")
        .into_iter()
        .map(|e| e.action)
        .collect();
    assert_eq!(
        actions,
        [
            "workflow.create",
            "workflow.run",
            "workflow.await",
            "workflow.approve",
            "workflow.run.failed"
        ]
    );
    assert_eq!(
        Audit::new(database).verify("w1").await.expect("verify"),
        None
    );
}

#[tokio::test]
async fn a_cancelled_run_ends_and_its_open_steps_are_skipped() {
    let database = db().await;
    let (wf, w) = workflow(&database).await;
    let run_id = wf
        .start_run(&w, 1, "{}", &wf_steps(), "ana", "{}")
        .await
        .expect("start");
    let run = wf
        .run("w1", "ana", &run_id)
        .await
        .expect("run")
        .expect("hers");
    wf.claim(&run_id, "a", 60_000).await.expect("claim");
    assert!(wf.cancel(&run, "ana").await.expect("cancel"));
    assert!(!wf.cancel(&run, "ana").await.expect("again"), "only once");
    assert!(
        wf.steps(&run_id)
            .await
            .expect("steps")
            .iter()
            .all(|s| s.state == "skipped")
    );
    assert!(
        wf.runs("w1", "ana", 10)
            .await
            .expect("runs")
            .iter()
            .all(|r| r.state == "cancelled")
    );
}
