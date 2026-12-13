//! Erasing a person: their words go, the workspace's things stay without their name, others are untouched, and the budget is not given back.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

use crate::common;

use axum::http::StatusCode;
use common::{Server, server, token};
use serde_json::{Value, json};

const BASE: &str = "/api/v1/workspaces/w1";

async fn make(s: &Server, who: &str, path: &str, body: Value) -> String {
    let made = s
        .call(
            "POST",
            &format!("{BASE}/{path}"),
            Some(&token(who)),
            Some(body),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    made.json()["id"].as_str().expect("id").to_owned()
}

async fn say(s: &Server, who: &str, text: &str) {
    let said = s.ask(BASE, &token(who), &Value::Null, text).await;
    assert!(said.body.contains("run.completed"), "{}", said.body);
}

async fn count(s: &Server, who: &str, path: &str) -> usize {
    s.call("GET", &format!("{BASE}/{path}"), Some(&token(who)), None)
        .await
        .json()["items"]
        .as_array()
        .expect("items")
        .len()
}

#[tokio::test]
async fn a_person_is_erased_by_themselves_or_an_admin_and_nobody_else_loses_anything() {
    let s = server(None).await;
    let (ana, bob, carol) = (token("ana"), token("bob"), token("carol"));
    say(&s, "bob", "my secret plan").await;
    say(&s, "ana", "ana's own words").await;
    let draft = make(
        &s,
        "bob",
        "agents",
        json!({"name": "draft", "instructions": "x"}),
    )
    .await;
    let shared = make(
        &s,
        "bob",
        "agents",
        json!({"name": "shared", "instructions": "y"}),
    )
    .await;
    s.call(
        "POST",
        &format!("{BASE}/agents/{shared}/publish"),
        Some(&bob),
        Some(json!({"version": 1})),
    )
    .await;
    // A workflow of ana's that bob runs, still waiting for a decision, with what bob typed in it.
    let flow = make(
        &s,
        "ana",
        "workflows",
        json!({"name": "sign-off", "definition": {"steps": [{"id": "ok", "kind": "approval", "message": "{{ input.what }}?"}]}}),
    )
    .await;
    s.call(
        "POST",
        &format!("{BASE}/workflows/{flow}/publish"),
        Some(&ana),
        Some(json!({"version": 1})),
    )
    .await;
    make(
        &s,
        "bob",
        &format!("workflows/{flow}/runs"),
        json!({"input": {"what": "my secret plan"}}),
    )
    .await;
    assert_eq!(count(&s, "bob", "workflow-runs").await, 1);
    let used = s
        .call("GET", &format!("{BASE}/budget"), Some(&ana), None)
        .await
        .json()["windows"]
        .clone();
    let erasures = format!("{BASE}/erasures");
    let erase = async |who: &str, subject: &str| {
        s.call(
            "POST",
            &erasures,
            Some(who),
            Some(json!({"subject": subject})),
        )
        .await
    };

    // Someone else's data is not a member's to erase.
    assert_eq!(erase(&carol, "bob").await.status, StatusCode::NOT_FOUND);
    for bad in ["", "erased"] {
        assert_eq!(erase(&ana, bad).await.status, StatusCode::BAD_REQUEST);
    }
    let done = erase(&ana, "bob").await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    assert_eq!(
        done.json(),
        json!({"conversations": 1, "workflow_runs": 1, "agents_deleted": 1, "workflows_deleted": 0})
    );

    // They are out of the workspace too. Added again, they start with nothing.
    let sessions = format!("{BASE}/sessions");
    let outside = s.call("GET", &sessions, Some(&bob), None).await;
    assert_eq!(outside.status, StatusCode::NOT_FOUND);
    let member = format!("{BASE}/members/bob");
    let again = Some(json!({"role": "member"}));
    let added = s.call("PUT", &member, Some(&ana), again).await;
    assert_eq!(added.status, StatusCode::NO_CONTENT, "{}", added.body);
    assert_eq!(count(&s, "bob", "sessions").await, 0);
    assert_eq!(count(&s, "bob", "workflow-runs").await, 0);
    assert_eq!(count(&s, "ana", "sessions").await, 1);
    // The unpublished agent is gone; the published one is the workspace's, and not bob's any more.
    assert_eq!(
        s.call("GET", &format!("{BASE}/agents/{draft}"), Some(&ana), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let kept = s
        .call("GET", &format!("{BASE}/agents/{shared}"), Some(&bob), None)
        .await
        .json();
    assert_eq!(kept["mine"], false);
    assert!(!kept.to_string().contains("\"bob\""), "{kept}");
    let after = s
        .call("GET", &format!("{BASE}/budget"), Some(&ana), None)
        .await
        .json()["windows"]
        .clone();
    assert_eq!(after, used, "erasing gives no budget back");

    // A person may erase themselves, and the trail says who asked for what and stays whole.
    let own = erase(&carol, "carol").await;
    assert_eq!(own.status, StatusCode::OK, "{}", own.body);
    let trail = s
        .call("GET", &format!("{BASE}/audit?limit=500"), Some(&ana), None)
        .await;
    assert!(trail.body.contains("person.erase"));
    assert!(!trail.body.contains("secret plan"));
    let whole = s
        .call("GET", &format!("{BASE}/audit/verify"), Some(&ana), None)
        .await;
    assert_eq!(whole.json()["intact"], true);
}
