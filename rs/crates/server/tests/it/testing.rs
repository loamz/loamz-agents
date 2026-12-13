//! Trying out a version of an agent: its maker tests a draft while another version is published, and the test keeps that version.
#![allow(clippy::expect_used)]

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::common::{Mode, Server, server, server_with, token};

const W: &str = "/api/v1/workspaces/w1";
const S: &str = "/api/v1/workspaces/w1/sessions";
const A: &str = "/api/v1/workspaces/w1/agents";
const PUBLISHED: &str = "You answer questions about sales.";
const DRAFT: &str = "You answer questions about sales, briefly.";

fn version(instructions: &str) -> Value {
    json!({"instructions": instructions, "tools": ["loamz-data.query"], "connections": {"loamz-data": ["c1"]}})
}

/// An agent of ana's with version 1 published and version 2 saved after it.
async fn agent_with_a_draft(s: &Server) -> String {
    let ana = token("ana");
    let mut first = version(PUBLISHED);
    first["name"] = json!("analyst");
    let made = s.call("POST", A, Some(&ana), Some(first)).await.json();
    let agent = made["id"].as_str().expect("id").to_owned();
    let publish = Some(json!({"version": 1}));
    let published = s
        .call("POST", &format!("{A}/{agent}/publish"), Some(&ana), publish)
        .await;
    assert_eq!(published.status, StatusCode::NO_CONTENT);
    let saved = s
        .call(
            "PUT",
            &format!("{A}/{agent}"),
            Some(&ana),
            Some(version(DRAFT)),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    agent
}

/// What the model was told to be, in each request since `from`.
fn instructions_since(s: &Server, from: usize) -> Vec<String> {
    let requests = s.requests.lock().expect("lock");
    let system = |r: &loamz_agents_kernel::ModelRequest| r.messages[0].text.clone();
    requests[from..].iter().map(system).collect()
}

fn asked(s: &Server) -> usize {
    s.requests.lock().expect("lock").len()
}

fn ids(list: &Value) -> Vec<String> {
    let items = list["items"].as_array().expect("items");
    let id = |item: &Value| item["id"].as_str().expect("id").to_owned();
    items.iter().map(id).collect()
}

fn id_of(chat: &str) -> String {
    chat.rsplit('/').next().expect("id").to_owned()
}

#[tokio::test]
async fn the_maker_tries_out_a_draft_while_another_version_is_published_and_keeps_it_after_a_tool_call()
 {
    let s = server_with(None, Mode::QueriesThenSays).await;
    let ana = token("ana");
    let agent = agent_with_a_draft(&s).await;

    let test = s
        .chat(W, &ana, json!({"agent_id": agent, "version": 2}))
        .await;
    assert_eq!(s.read(&test, &ana).await["version"], 2);
    let from = asked(&s);
    let r = s.say(&test, &ana, json!({"text": "how many sales?"})).await;
    assert!(r.body.contains("run.completed"), "{}", r.body);
    // Asked twice, before and after the tool: both times as the draft.
    assert_eq!(instructions_since(&s, from), [DRAFT, DRAFT]);

    // A conversation that tries out nothing still follows what is published.
    let plain = s.chat(W, &ana, json!({"agent_id": agent})).await;
    assert!(s.read(&plain, &ana).await.get("version").is_none());
    let from = asked(&s);
    s.say(&plain, &ana, json!({"text": "how many sales?"}))
        .await;
    assert_eq!(instructions_since(&s, from), [PUBLISHED, PUBLISHED]);

    // Tests are listed apart, so they stay out of the person's conversations.
    let listed = s.call("GET", S, Some(&ana), None).await.json();
    assert_eq!(ids(&listed), [id_of(&plain)]);
    let tests = format!("{S}?testing=true&agent_id={agent}");
    let listed = s.call("GET", &tests, Some(&ana), None).await.json();
    assert_eq!(ids(&listed), [id_of(&test)]);
    let other = format!("{S}?testing=true&agent_id=another");
    let listed = s.call("GET", &other, Some(&ana), None).await.json();
    assert!(ids(&listed).is_empty());

    // The test moves to another version from its next answer on.
    let back = Some(json!({"version": 1}));
    let changed = s.call("PATCH", &test, Some(&ana), back.clone()).await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT, "{}", changed.body);
    assert_eq!(s.read(&test, &ana).await["version"], 1);
    let from = asked(&s);
    s.say(&test, &ana, json!({"text": "and now?"})).await;
    assert_eq!(instructions_since(&s, from), [PUBLISHED, PUBLISHED]);
    // A conversation that tries out nothing does not start to.
    let refused = s.call("PATCH", &plain, Some(&ana), back).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn others_try_out_only_the_published_version_and_lose_it_when_another_is_published() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let agent = agent_with_a_draft(&s).await;
    let start = async |who: &str, body: Value| s.call("POST", S, Some(who), Some(body)).await;

    let refusals = [
        (&bob, json!({"agent_id": agent, "version": 2})),
        (&ana, json!({"agent_id": agent, "version": 9})),
        (&ana, json!({"agent_id": agent, "version": 0})),
        (&ana, json!({"version": 1})),
        (
            &ana,
            json!({"kind": "always_on", "title": "Night", "agent_id": agent, "version": 1}),
        ),
    ];
    for (who, body) in refusals {
        let refused = start(who, body.clone()).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{body}");
    }
    let made = start(&bob, json!({"agent_id": agent, "version": 1})).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let test = format!("{S}/{}", made.json()["id"].as_str().expect("id"));
    let to_draft = Some(json!({"version": 2}));
    let refused = s.call("PATCH", &test, Some(&bob), to_draft).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    // Once version 2 is published, version 1 is nobody's but its maker's to try.
    let publish = Some(json!({"version": 2}));
    s.call("POST", &format!("{A}/{agent}/publish"), Some(&ana), publish)
        .await;
    let refused = s.say(&test, &bob, json!({"text": "hi"})).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let listed = format!("{S}?kind=always_on&testing=true");
    let listed = s.call("GET", &listed, Some(&ana), None).await;
    assert_eq!(listed.status, StatusCode::BAD_REQUEST);
}
