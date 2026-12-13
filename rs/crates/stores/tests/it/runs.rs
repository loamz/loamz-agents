//! Workflows on a real database: steps run side by side, wait, go on after a lost server, stop, and an event starts a run once.
#![allow(clippy::expect_used)]

use std::time::Duration;

use loamz_agents_kernel::{Approval, ModelRequest, Recovery, Topic};
use loamz_agents_stores::{
    Audit, DecisionResult, Events, NewEvent, NewTrigger, PublishResult, Run, SessionKind, StepRow,
    TriggerTarget, Triggers, When, Workflow, Workflows,
};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use crate::{
    sessions::number,
    stage::{Doer, Reply, Script, Stage, newest, text},
};

fn agent(id: &str, needs: &[&str], prompt: &str) -> Value {
    json!({"id": id, "needs": needs, "kind": "agent", "agent_id": "a1", "prompt": prompt})
}

fn asks(id: &str, needs: &[&str], message: &str) -> Value {
    json!({"id": id, "needs": needs, "kind": "approval", "message": message})
}

/// Repeats what it was told, except that it fails at `fail`, hangs at `hang` and pays at `pay`.
fn says(request: &ModelRequest) -> Reply {
    match newest(request).text.as_str() {
        "fail" => Reply::Fails,
        "hang" => Reply::Hangs("hm"),
        "pay" => Reply::Calls(vec![("p", "pay")]),
        other => text(format!("<{other}>")),
    }
}

/// A stage on which Ana's workflow has been published.
struct Flow {
    stage: Stage,
    workflows: Workflows,
    workflow: Workflow,
}

impl Flow {
    async fn new(script: Script, steps: Value) -> Self {
        let stage = Stage::new(script).await;
        let workflows = Workflows::new(stage.db.clone());
        let definition = json!({ "steps": steps }).to_string();
        let made = workflows.create("w1", "ana", "report", &definition).await;
        let workflow = made.expect("create").expect("the name is free");
        let published = workflows.publish(&workflow, 1, "ana").await;
        published.expect("publish");
        Self {
            stage,
            workflows,
            workflow,
        }
    }

    async fn start(&self, person: &str, input: &Value) -> String {
        let version = self.workflows.version(&self.workflow.id, 1).await;
        let version = version.expect("version").expect("version 1");
        let input = input.to_string();
        let started = self
            .workflows
            .start_run(&self.workflow, &version, person, &input)
            .await;
        started.expect("start")
    }

    async fn run(&self, id: &str) -> Run {
        let run = self.workflows.run("w1", "ana", id).await;
        run.expect("run").expect("the owner sees it")
    }

    /// The steps in the order of their ids, each with its state and what it said or why it failed.
    async fn steps(&self, id: &str) -> Vec<(String, String)> {
        let told = |s: StepRow| (s.state, format!("{}{}", s.output, s.error));
        let steps = self.workflows.steps(id).await.expect("steps");
        steps.into_iter().map(told).collect()
    }

    async fn until(&self, id: &str, step: usize, state: &str) {
        let begun = Instant::now();
        while self.steps(id).await[step].0 != state {
            let steps = self.steps(id).await;
            assert!(begun.elapsed() < Duration::from_secs(10), "{steps:?}");
            sleep(Duration::from_millis(5)).await;
        }
    }

    async fn over(&self, id: &str) -> String {
        let begun = Instant::now();
        loop {
            let run = self.run(id).await;
            if run.state != "running" {
                assert!(run.finished_ms > 0);
                return run.state;
            }
            let steps = self.steps(id).await;
            assert!(begun.elapsed() < Duration::from_secs(10), "{steps:?}");
            sleep(Duration::from_millis(5)).await;
        }
    }
}

fn step(state: &str, said: &str) -> (String, String) {
    (state.to_owned(), said.to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steps_run_as_soon_as_what_they_need_is_there() {
    let steps = json!([
        agent("a", &[], "{{ input.city }}"),
        agent("b", &[], "two"),
        agent("c", &["a", "b"], "{{ steps.a.output }}{{ steps.b.output }}"),
    ]);
    let flow = Flow::new(Script::new(says), steps).await;
    let run = flow.start("bo", &json!({"city": "Graz"})).await;
    assert_eq!(flow.over(&run).await, "succeeded");
    let told = [
        step("succeeded", "<Graz>"),
        step("succeeded", "<two>"),
        step("succeeded", "<<Graz><two>>"),
    ];
    assert_eq!(flow.steps(&run).await, told);
    // Whoever started it sees it and the workflow's owner does; nobody else.
    let seen = |workspace, person| flow.workflows.run(workspace, person, &run);
    assert!(seen("w1", "bo").await.expect("run").is_some());
    assert!(seen("w1", "carol").await.expect("run").is_none());
    assert!(seen("w2", "bo").await.expect("run").is_none());
    // Their conversations are nobody's chats, and what they used is counted.
    let sessions = &flow.stage.sessions;
    let chats = sessions.list("w1", SessionKind::Chat, Some("bo")).await;
    assert!(chats.expect("list").is_empty());
    let used = "SELECT CAST(SUM(input_tokens) AS BIGINT) FROM token_usage";
    assert_eq!(number(&flow.stage, used).await, 300);
    let audit = Audit::new(flow.stage.db.clone());
    assert_eq!(audit.verify("w1").await.expect("verify"), None);
    flow.stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_cannot_go_on_is_skipped_and_the_rest_is_finished() {
    let steps = json!([
        agent("a", &[], "fail"),
        agent("b", &["a"], "never"),
        agent("c", &[], "fine"),
        agent("d", &["c"], "{{ input.missing }}"),
        asks("e", &["d"], "never asked"),
    ]);
    let flow = Flow::new(Script::new(says), steps).await;
    let run = flow.start("ana", &json!({})).await;
    assert_eq!(flow.over(&run).await, "failed");
    let steps = flow.steps(&run).await;
    assert_eq!((&*steps[0].0, &*steps[1].0), ("failed", "skipped"));
    assert_eq!(steps[2], step("succeeded", "<fine>"));
    assert_eq!((&*steps[3].0, &*steps[4].0), ("failed", "skipped"));
    assert!(steps[3].1.contains("could not be filled in"), "{steps:?}");
    assert!(flow.stage.waiting().await.is_empty());
    flow.stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_waits_for_a_person_and_goes_on_with_what_they_say() {
    let steps = json!([
        agent("a", &[], "draft"),
        asks("b", &["a"], "Send {{ steps.a.output }}?"),
        agent("c", &["b"], "sent: {{ steps.b.output }}"),
    ]);
    let flow = Flow::new(Script::new(says), steps).await;
    let (stage, mut ended) = (&flow.stage, Vec::new());
    for (yes, comment) in [(true, "go ahead"), (false, "not yet")] {
        let run = flow.start("bo", &json!({})).await;
        flow.until(&run, 1, "awaiting_approval").await;
        let waits = stage.waiting().await;
        assert_eq!((waits.len(), &*waits[0].question), (1, "Send <draft>?"));
        let asking = waits[0].step.as_ref().expect("a step asks");
        assert_eq!((&*asking.run, &*asking.started_by), (&*run, "bo"));
        assert!(waits[0].call.is_none());
        let decided = |by| stage.verdict(&waits[0].id, by, yes, comment);
        assert_eq!(decided("carol").await, DecisionResult::NotFound);
        assert_eq!(decided("ana").await, DecisionResult::Recorded);
        assert_eq!(decided("bo").await, DecisionResult::AlreadyDecided);
        ended.push((flow.over(&run).await, flow.steps(&run).await.split_off(1)));
    }
    let yes = vec![
        step("succeeded", "go ahead"),
        step("succeeded", "<sent: go ahead>"),
    ];
    let no = vec![step("failed", "refused: not yet"), step("skipped", "")];
    assert_eq!(
        ended,
        [("succeeded".to_owned(), yes), ("failed".to_owned(), no)]
    );
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_agent_in_a_run_asks_before_it_acts_like_every_other() {
    let pay = Doer::new("pay", Recovery::Ask, Approval::Always);
    let steps = json!([agent("a", &[], "pay"), agent("b", &["a"], "thanks")]);
    let flow = Flow::new(Script::new(says).tool(pay.clone()), steps).await;
    let run = flow.start("ana", &json!({})).await;
    flow.until(&run, 0, "awaiting_approval").await;
    let waits = flow.stage.waiting().await;
    let (call, asking) = (waits[0].call.as_ref(), waits[0].step.as_ref());
    assert_eq!(call.map(|c| &*c.tool), Some("pay"));
    assert_eq!(asking.map(|s| (&*s.run, &*s.step)), Some((&*run, "a")));
    assert!(pay.made().is_empty());
    assert_eq!(flow.stage.decide(true).await, "Run pay?");
    assert_eq!(flow.over(&run).await, "succeeded");
    assert_eq!(pay.made().len(), 1);
    assert_eq!(flow.steps(&run).await[0], step("succeeded", "<done>"));
    flow.stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_goes_on_from_the_last_saved_step_when_a_server_is_lost() {
    for (at, after) in [(0, true), (1, false), (1, true), (2, false), (3, true)] {
        let mut script = Script::new(says);
        script.crash = Some((at, after));
        let steps = json!([agent("a", &[], "one"), agent("b", &["a"], "two")]);
        let flow = Flow::new(script, steps).await;
        let run = flow.start("ana", &json!({})).await;
        assert_eq!(flow.over(&run).await, "succeeded", "at {at}, after {after}");
        let told = [step("succeeded", "<one>"), step("succeeded", "<two>")];
        assert_eq!(flow.steps(&run).await, told);
        let turns = "SELECT COUNT(*) FROM sessions WHERE kind = 'step'";
        assert_eq!(number(&flow.stage, turns).await, 2);
        flow.stage.runtime.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stopped_run_stops_its_agents_and_its_questions() {
    let steps = json!([
        agent("a", &[], "hang"),
        asks("b", &[], "Go on?"),
        agent("c", &["a", "b"], "never"),
    ]);
    let flow = Flow::new(Script::new(says), steps).await;
    let run = flow.start("ana", &json!({})).await;
    while flow.stage.model.asked.lock().expect("lock").is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    let question = flow.stage.waiting().await.remove(0);
    let row = flow.run(&run).await;
    assert!(flow.workflows.stop(&row, "ana").await.expect("stop"));
    assert!(!flow.workflows.stop(&row, "ana").await.expect("only once"));
    assert_eq!(flow.over(&run).await, "stopped");
    assert!(flow.steps(&run).await.iter().all(|s| s.0 == "skipped"));
    assert!(flow.stage.waiting().await.is_empty());
    let late = flow.stage.verdict(&question.id, "ana", true, "").await;
    assert_eq!(late, DecisionResult::AlreadyDecided);
    let begun = Instant::now();
    let open = "SELECT COUNT(*) FROM tasks WHERE state IN ('queued', 'running')";
    while number(&flow.stage, open).await > 0 {
        assert!(begun.elapsed() < Duration::from_secs(10), "still working");
        sleep(Duration::from_millis(5)).await;
    }
    let stopped = "SELECT COUNT(*) FROM tasks WHERE state = 'stopped'";
    assert_eq!(number(&flow.stage, stopped).await, 1);
    assert!(flow.steps(&run).await.iter().all(|s| s.0 == "skipped"));
    flow.stage.runtime.close().await;
}

#[tokio::test]
async fn triggers_made_in_the_same_moment_are_listed_in_the_order_they_were_made() {
    let flow = Flow::new(Script::new(says), json!([agent("a", &[], "go")])).await;
    let triggers = Triggers::new(flow.stage.db.clone());
    let names: Vec<String> = (0..12).map(|n| format!("topic-{n}")).collect();
    for name in &names {
        let topic = Topic::new(name).expect("topic");
        let new = NewTrigger {
            workspace: "w1",
            target: TriggerTarget::Workflow(&flow.workflow),
            when: When::Topic(&topic),
            message: "",
            by: "ana",
        };
        triggers.add(&new).await.expect("sql").expect("trigger");
    }
    let listed = triggers
        .of_workflow("w1", &flow.workflow.id)
        .await
        .expect("triggers");
    let listed: Vec<_> = listed.iter().map(|t| t.topic.clone()).collect();
    assert_eq!(listed, names);
    flow.stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_event_is_heard_once_by_every_workflow_that_listens() {
    let steps = json!([agent("a", &[], "order {{ input.n }}")]);
    let flow = Flow::new(Script::new(says), steps).await;
    let events = Events::new(flow.stage.db.clone());
    let topics = ["orders", "alerts"].map(|t| Topic::new(t).expect("topic"));
    let triggers = Triggers::new(flow.stage.db.clone());
    for topic in &topics {
        let new = NewTrigger {
            workspace: "w1",
            target: TriggerTarget::Workflow(&flow.workflow),
            when: When::Topic(topic),
            message: "",
            by: "ana",
        };
        triggers.add(&new).await.expect("sql").expect("trigger");
    }
    let heard = triggers
        .of_workflow("w1", &flow.workflow.id)
        .await
        .expect("triggers");
    let heard: Vec<_> = heard.iter().map(|t| t.topic.as_str()).collect();
    assert_eq!(heard, ["orders", "alerts"]);
    // A workflow starts on a topic only.
    let daily = When::Schedule {
        cron: "0 9 * * *",
        zone: "UTC",
    };
    let new = NewTrigger {
        workspace: "w1",
        target: TriggerTarget::Workflow(&flow.workflow),
        when: daily,
        message: "",
        by: "ana",
    };
    assert!(triggers.add(&new).await.expect("sql").is_err());
    let publish = |workspace, topic, id, person| {
        let (events, topic) = (&events, &topics[topic]);
        async move {
            let body = "{\"n\": 7}";
            let event = NewEvent {
                topic,
                id,
                body,
                person,
            };
            events.publish(workspace, &event).await.expect("publish")
        }
    };
    let PublishResult::Delivered(id, 1) = publish("w1", 0, "o-7", Some("bo")).await else {
        panic!("one workflow listens")
    };
    assert_eq!(
        publish("w1", 0, "o-7", Some("bo")).await,
        PublishResult::Duplicate(id)
    );
    // The same id on another topic is something else; another workspace has its own.
    let other = publish("w1", 1, "o-7", None).await;
    assert!(matches!(other, PublishResult::Delivered(_, 1)));
    let nobody = publish("w2", 0, "o-7", None).await;
    assert!(matches!(nobody, PublishResult::Delivered(_, 0)));
    // It is the run of whoever said it, or else of the workflow's owner.
    for person in ["bo", "ana"] {
        let runs = flow.workflows.runs("w1", person, 10).await.expect("runs");
        assert_eq!(runs.len(), 1, "{person}");
        assert_eq!(flow.over(&runs[0].id).await, "succeeded");
        let said = flow.steps(&runs[0].id).await;
        assert_eq!(said, [step("succeeded", "<order 7>")]);
    }
    flow.stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_keeps_its_own_copy_and_outlives_its_workflow() {
    let steps = json!([asks("a", &[], "Go on?"), agent("b", &["a"], "old")]);
    let flow = Flow::new(Script::new(says), steps).await;
    let run = flow.start("ana", &json!({})).await;
    let newer = json!({"steps": [agent("a", &[], "new")]}).to_string();
    let added = flow.workflows.add_version(&flow.workflow, &newer, "ana");
    assert_eq!(added.await.expect("version"), 2);
    let deleted = flow.workflows.delete(&flow.workflow, "ana").await;
    deleted.expect("delete");
    flow.stage.decide(true).await;
    let begun = Instant::now();
    while flow.steps(&run).await[1] != step("succeeded", "<old>") {
        assert!(begun.elapsed() < Duration::from_secs(10), "never went on");
        sleep(Duration::from_millis(5)).await;
    }
    flow.stage.runtime.close().await;
}
