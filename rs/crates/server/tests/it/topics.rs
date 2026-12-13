//! Topics through the API: a message published to a topic starts a run of every workflow that listens to it, and only the right people
//! may publish or set what a workflow listens to.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

use crate::common;

use axum::http::StatusCode;
use common::{EVENTUAL_TIMEOUT, Server, eventually, server, token};
use serde_json::json;

const BASE: &str = "/api/v1/workspaces/w1";

async fn listening_workflow(s: &Server) -> String {
    let ana = token("ana");
    let agent = s
        .call(
            "POST",
            &format!("{BASE}/agents"),
            Some(&ana),
            Some(json!({"name": "clerk", "instructions": "You handle orders."})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("agent")
        .to_owned();
    s.call(
        "POST",
        &format!("{BASE}/agents/{agent}/publish"),
        Some(&ana),
        Some(json!({"version": 1})),
    )
    .await;
    let made = s
        .call(
            "POST",
            &format!("{BASE}/workflows"),
            Some(&ana),
            Some(json!({"name": "orders", "definition": {"steps": [
                {"id": "handle", "kind": "agent", "agent_id": agent, "prompt": "Handle order {{ input.order }}"}
            ]}})),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    made.json()["id"].as_str().expect("id").to_owned()
}

async fn runs_of(s: &Server, who: &str) -> Vec<serde_json::Value> {
    s.call(
        "GET",
        &format!("{BASE}/workflow-runs"),
        Some(&token(who)),
        None,
    )
    .await
    .json()["items"]
        .as_array()
        .expect("items")
        .clone()
}

#[tokio::test]
async fn a_message_on_a_topic_starts_a_run_of_each_workflow_that_listens_and_nobody_else_is_touched()
 {
    let s = server(None).await;
    let (ana, bob, carol) = (token("ana"), token("bob"), token("carol"));
    let id = listening_workflow(&s).await;
    let triggers = format!("{BASE}/triggers");
    let publish = |topic: &str| format!("{BASE}/topics/{topic}/messages");
    let on = |topic: &str| json!({"workflow_id": id, "topic": topic});

    // Only its maker sets what a workflow listens to, and only to plain topic names.
    let bobs = s
        .call("POST", &triggers, Some(&bob), Some(on("orders")))
        .await;
    assert_eq!(
        bobs.status,
        StatusCode::NOT_FOUND,
        "not published yet: bob cannot even see it"
    );
    for bad in [
        on("a b"),
        on(""),
        json!({"workflow_id": id, "schedule": {"cron": "0 9 * * *", "zone": "UTC"}}),
        json!({"workflow_id": id}),
        json!({"topic": "orders"}),
    ] {
        let refused = s.call("POST", &triggers, Some(&ana), Some(bad)).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    }
    for topic in ["orders", "alerts"] {
        let set = s.call("POST", &triggers, Some(&ana), Some(on(topic))).await;
        assert_eq!(set.status, StatusCode::CREATED, "{}", set.body);
    }
    let listed = s
        .call(
            "GET",
            &format!("{triggers}?workflow_id={id}"),
            Some(&ana),
            None,
        )
        .await
        .json();
    let topics: Vec<_> = listed["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|t| t["topic"].as_str().expect("topic").to_owned())
        .collect();
    assert_eq!(topics, ["orders", "alerts"]);
    let first = listed["items"][1]["id"].as_str().expect("id").to_owned();

    // Published, anyone who builds in the workspace may send a message; a viewer may not.
    s.call(
        "POST",
        &format!("{BASE}/workflows/{id}/publish"),
        Some(&ana),
        Some(json!({"version": 1})),
    )
    .await;
    let removed = s
        .call("DELETE", &format!("{triggers}/{first}"), Some(&bob), None)
        .await;
    assert_eq!(
        removed.status,
        StatusCode::BAD_REQUEST,
        "only its maker changes it"
    );
    assert_eq!(
        s.call(
            "POST",
            &publish("orders"),
            Some(&carol),
            Some(json!({"body": {}}))
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        s.call(
            "POST",
            &publish("a%20b"),
            Some(&bob),
            Some(json!({"body": {}}))
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );

    // Sending it again, because the first answer got lost, starts nothing more.
    let mut ids = Vec::new();
    for delivered in [1, 0] {
        let order = json!({"id": "order-42", "body": {"order": 42}});
        let sent = s
            .call("POST", &publish("orders"), Some(&bob), Some(order))
            .await;
        assert_eq!(sent.status, StatusCode::ACCEPTED, "{}", sent.body);
        let sent = sent.json();
        assert_eq!(sent["delivered"], delivered);
        ids.push(sent["id"].clone());
    }
    assert_eq!(ids[0], ids[1]);
    let nobody = s
        .call(
            "POST",
            &publish("unheard"),
            Some(&bob),
            Some(json!({"body": 1})),
        )
        .await;
    assert_eq!(nobody.json()["delivered"], 0);

    // The run is the one of the person who published the message.
    let found = eventually(EVENTUAL_TIMEOUT, || async {
        let found = runs_of(&s, "bob").await;
        found
            .iter()
            .any(|r| r["state"] == "succeeded")
            .then_some(found)
    })
    .await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["state"], "succeeded");
    assert!(runs_of(&s, "carol").await.is_empty());

    // The workflow going away takes its triggers with it: the same message now reaches nobody.
    assert_eq!(
        s.call(
            "DELETE",
            &format!("{BASE}/workflows/{id}"),
            Some(&ana),
            None
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    let after = s
        .call(
            "POST",
            &publish("orders"),
            Some(&bob),
            Some(json!({"body": {"order": 43}})),
        )
        .await;
    assert_eq!(after.json()["delivered"], 0);
}
