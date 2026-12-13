//! Workflows through the API: who may make and run them, and that a run goes step by step, waits for a person, and ends as it should.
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

use crate::common;

use axum::http::StatusCode;
use common::{EVENTUAL_TIMEOUT, Server, eventually, server, token};
use serde_json::{Value, json};

const BASE: &str = "/api/v1/workspaces/w1";

async fn an_agent(s: &Server) -> String {
    let ana = token("ana");
    let made = s
        .call(
            "POST",
            &format!("{BASE}/agents"),
            Some(&ana),
            Some(json!({"name": "writer", "instructions": "You write."})),
        )
        .await;
    let id = made.json()["id"].as_str().expect("agent id").to_owned();
    s.call(
        "POST",
        &format!("{BASE}/agents/{id}/publish"),
        Some(&ana),
        Some(json!({"version": 1})),
    )
    .await;
    id
}

fn definition(agent: &str) -> Value {
    json!({"steps": [
        {"id": "draft", "kind": "agent", "agent_id": agent, "prompt": "Write about {{ input.topic }}"},
        {"id": "check", "kind": "approval", "message": "Good enough?", "needs": ["draft"]},
        {"id": "polish", "kind": "agent", "agent_id": agent, "prompt": "Polish this: {{ steps.draft.output }}", "needs": ["check"]},
    ]})
}

/// Makes and publishes the workflow as ana; returns its id.
async fn published(s: &Server, agent: &str) -> String {
    let ana = token("ana");
    let made = s
        .call(
            "POST",
            &format!("{BASE}/workflows"),
            Some(&ana),
            Some(json!({"name": "report", "definition": definition(agent)})),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let id = made.json()["id"].as_str().expect("id").to_owned();
    assert_eq!(
        s.call(
            "POST",
            &format!("{BASE}/workflows/{id}/publish"),
            Some(&ana),
            Some(json!({"version": 1}))
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    id
}

async fn step_state(s: &Server, who: &str, run: &str, step: &str) -> String {
    let v = s
        .call(
            "GET",
            &format!("{BASE}/workflow-runs/{run}"),
            Some(&token(who)),
            None,
        )
        .await
        .json();
    v["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .find(|x| x["id"] == step)
        .map_or_else(String::new, |x| {
            x["state"].as_str().expect("state").to_owned()
        })
}

async fn wait_for_step(s: &Server, who: &str, run: &str, step: &str, state: &str) {
    eventually(EVENTUAL_TIMEOUT, || async {
        (step_state(s, who, run, step).await == state).then_some(())
    })
    .await;
}

async fn wait_for_run(s: &Server, who: &str, run: &str, state: &str) {
    eventually(EVENTUAL_TIMEOUT, || async {
        let v = s
            .call(
                "GET",
                &format!("{BASE}/workflow-runs/{run}"),
                Some(&token(who)),
                None,
            )
            .await
            .json();
        (v["state"] == state).then_some(())
    })
    .await;
}

/// Where to decide the only question that waits in the run.
async fn approval_path(s: &Server, who: &str, run: &str) -> String {
    let path = format!("{BASE}/workflow-runs/{run}");
    let run = s.call("GET", &path, Some(&token(who)), None).await.json();
    let waiting = run["approvals"].as_array().expect("approvals");
    assert_eq!(waiting.len(), 1, "{run}");
    let id = waiting[0]["id"].as_str().expect("id");
    format!("{BASE}/approvals/{id}")
}

#[tokio::test]
async fn a_definition_that_cannot_run_is_refused_and_an_agent_must_be_one_the_workspace_has() {
    let s = server(None).await;
    let (ana, carol) = (token("ana"), token("carol"));
    let agent = an_agent(&s).await;
    let post = |who: &str, body: Value| {
        let (s, who) = (&s, who.to_owned());
        async move {
            s.call("POST", &format!("{BASE}/workflows"), Some(&who), Some(body))
                .await
        }
    };
    assert_eq!(
        post(
            &carol,
            json!({"name": "x", "definition": definition(&agent)})
        )
        .await
        .status,
        StatusCode::BAD_REQUEST,
        "a viewer cannot make workflows"
    );
    for bad in [
        json!({"steps": []}),
        json!({"steps": [{"id": "a", "kind": "agent", "agent_id": agent, "prompt": "p", "needs": ["a"]}]}),
        json!({"steps": [{"id": "a", "kind": "agent", "agent_id": "nobody", "prompt": "p"}]}),
        json!({"steps": [{"id": "a", "kind": "agent", "agent_id": agent, "prompt": "{{ broken"}]}),
    ] {
        let r = post(&ana, json!({"name": "x", "definition": bad})).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
    }
    assert_eq!(
        post(
            &ana,
            json!({"name": "ok", "definition": definition(&agent)})
        )
        .await
        .status,
        StatusCode::CREATED
    );
    assert_eq!(
        post(
            &ana,
            json!({"name": "ok", "definition": definition(&agent)})
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn a_workflow_is_seen_and_run_by_the_workspace_only_when_published() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let agent = an_agent(&s).await;
    let id = s
        .call(
            "POST",
            &format!("{BASE}/workflows"),
            Some(&ana),
            Some(json!({"name": "report", "definition": definition(&agent)})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    assert!(
        s.call("GET", &format!("{BASE}/workflows"), Some(&bob), None)
            .await
            .json()["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    assert_eq!(
        s.call(
            "POST",
            &format!("{BASE}/workflows/{id}/runs"),
            Some(&bob),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            "POST",
            &format!("{BASE}/workflows/{id}/publish"),
            Some(&ana),
            Some(json!({"version": 1}))
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call("GET", &format!("{BASE}/workflows"), Some(&bob), None)
            .await
            .json()["items"]
            .as_array()
            .expect("items")
            .len(),
        1
    );
    assert_eq!(
        s.call(
            "PUT",
            &format!("{BASE}/workflows/{id}"),
            Some(&bob),
            Some(json!({"definition": definition(&agent)}))
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        s.call(
            "DELETE",
            &format!("{BASE}/workflows/{id}"),
            Some(&bob),
            None
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        s.call(
            "POST",
            &format!("{BASE}/workflows/{id}/runs"),
            Some(&bob),
            Some(json!({"input": {"topic": "sales"}}))
        )
        .await
        .status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn a_run_goes_step_by_step_waits_for_a_person_and_fills_each_prompt_from_what_came_before() {
    let s = server(None).await;
    let (ana, bob, carol) = (token("ana"), token("bob"), token("carol"));
    let agent = an_agent(&s).await;
    let wf = published(&s, &agent).await;
    let started = s
        .call(
            "POST",
            &format!("{BASE}/workflows/{wf}/runs"),
            Some(&bob),
            Some(json!({"input": {"topic": "sales"}})),
        )
        .await;
    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    let run = started.json()["id"].as_str().expect("run").to_owned();
    // The first step is an agent's; the approval after it waits for a decision and nothing after it has started.
    wait_for_step(&s, "bob", &run, "check", "awaiting_approval").await;
    assert_eq!(step_state(&s, "bob", &run, "draft").await, "succeeded");
    assert_eq!(step_state(&s, "bob", &run, "polish").await, "pending");
    let first = s.requests.lock().expect("lock")[0].clone();
    assert_eq!(
        first.messages.last().expect("last").text,
        "Write about sales"
    );
    // Only the person who started the run and the workflow's owner can see or decide.
    let waiting = |who: &str| {
        let (s, who) = (&s, who.to_owned());
        async move {
            let r = s
                .call(
                    "GET",
                    &format!("{BASE}/approvals"),
                    Some(&token(&who)),
                    None,
                )
                .await;
            r.json()["items"]
                .as_array()
                .unwrap_or_else(|| panic!("{} {}", r.status, r.body))
                .len()
        }
    };
    assert_eq!(
        (
            waiting("bob").await,
            waiting("ana").await,
            waiting("carol").await
        ),
        (1, 1, 0)
    );
    assert_eq!(
        s.call(
            "GET",
            &format!("{BASE}/workflow-runs/{run}"),
            Some(&carol),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    let decision = approval_path(&s, "bob", &run).await;
    assert_eq!(
        s.call(
            "POST",
            &decision,
            Some(&carol),
            Some(json!({"approve": true}))
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            "POST",
            &decision,
            Some(&ana),
            Some(json!({"approve": true, "comment": "ship it"}))
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call(
            "POST",
            &decision,
            Some(&bob),
            Some(json!({"approve": true}))
        )
        .await
        .status,
        StatusCode::CONFLICT,
        "decided once"
    );
    wait_for_run(&s, "bob", &run, "succeeded").await;
    // What the agents' steps cost counts against the workspace's budget.
    let spent = s
        .call(
            "GET",
            "/api/v1/workspaces/w1/budget",
            Some(&token("bob")),
            None,
        )
        .await
        .json();
    assert!(
        spent["windows"][0]["used_tokens"].as_i64().expect("used") > 0,
        "{spent}"
    );
    let done = s
        .call(
            "GET",
            &format!("{BASE}/workflow-runs/{run}"),
            Some(&bob),
            None,
        )
        .await
        .json();
    let polish = done["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .find(|x| x["id"] == "polish")
        .expect("polish")
        .clone();
    assert_eq!(polish["state"], "succeeded");
    let last = s
        .requests
        .lock()
        .expect("lock")
        .last()
        .expect("a request")
        .clone();
    assert_eq!(
        last.messages.last().expect("last").text,
        "Polish this: you gave 2 messages",
        "the second agent was given the first one's answer"
    );
    assert_eq!(
        done["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .find(|x| x["id"] == "check")
            .expect("check")["decided_by"],
        "ana"
    );
}

#[tokio::test]
async fn a_refusal_fails_the_step_skips_what_comes_after_and_ends_the_run_failed() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let agent = an_agent(&s).await;
    let wf = published(&s, &agent).await;
    let run = s
        .call(
            "POST",
            &format!("{BASE}/workflows/{wf}/runs"),
            Some(&bob),
            Some(json!({"input": {"topic": "x"}})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("run")
        .to_owned();
    wait_for_step(&s, "bob", &run, "check", "awaiting_approval").await;
    let decision = approval_path(&s, "ana", &run).await;
    assert_eq!(
        s.call(
            "POST",
            &decision,
            Some(&ana),
            Some(json!({"approve": false, "comment": "too long"}))
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    wait_for_run(&s, "bob", &run, "failed").await;
    assert_eq!(step_state(&s, "bob", &run, "check").await, "failed");
    assert_eq!(step_state(&s, "bob", &run, "polish").await, "skipped");
    assert_eq!(
        s.requests.lock().expect("lock").len(),
        1,
        "the agent after the refusal never ran"
    );
}

#[tokio::test]
async fn a_run_can_be_stopped_while_it_waits_and_not_twice() {
    let s = server(None).await;
    let bob = token("bob");
    let agent = an_agent(&s).await;
    let wf = published(&s, &agent).await;
    let run = s
        .call(
            "POST",
            &format!("{BASE}/workflows/{wf}/runs"),
            Some(&bob),
            Some(json!({"input": {"topic": "x"}})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("run")
        .to_owned();
    wait_for_step(&s, "bob", &run, "check", "awaiting_approval").await;
    assert_eq!(
        s.call(
            "POST",
            &format!("{BASE}/workflow-runs/{run}/stop"),
            Some(&bob),
            None
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call(
            "POST",
            &format!("{BASE}/workflow-runs/{run}/stop"),
            Some(&bob),
            None
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
    wait_for_run(&s, "bob", &run, "stopped").await;
    assert!(
        s.call("GET", &format!("{BASE}/approvals"), Some(&bob), None)
            .await
            .json()["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
}
