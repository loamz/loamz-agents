//! Deployments as the workspace's members manage them: who may do what, which version runs, and what switching off, withdrawing and
//! deleting do to what their customers asked.
#![allow(clippy::expect_used, clippy::too_many_lines)]

use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::{
    ag_ui::{Deployed, W, agui, answering, asked, events, run, said, talker},
    common::{Server, server, server_with, token},
};

async fn status(
    s: &Server,
    method: &str,
    path: &str,
    who: &str,
    body: Option<Value>,
) -> StatusCode {
    s.call(method, path, Some(&token(who)), body).await.status
}

/// An agent of `owner`'s, published.
async fn agent(s: &Server, owner: &str, name: &str) -> String {
    let body = json!({"name": name, "instructions": "You help.", "tools": []});
    let made = s
        .call(
            "POST",
            &format!("{W}/agents"),
            Some(&token(owner)),
            Some(body),
        )
        .await;
    let id = made.json()["id"].as_str().expect("agent").to_owned();
    let publish = Some(json!({"version": 1}));
    s.call(
        "POST",
        &format!("{W}/agents/{id}/publish"),
        Some(&token(owner)),
        publish,
    )
    .await;
    id
}

async fn deployment(s: &Server, who: &str, agent: &str) -> (StatusCode, Value) {
    let made = s
        .call(
            "POST",
            &format!("{W}/deployments"),
            Some(&token(who)),
            Some(json!({"agent_id": agent, "name": "App"})),
        )
        .await;
    (made.status, made.json())
}

#[tokio::test]
async fn each_role_does_only_what_the_table_says() {
    let s = server(None).await;
    let bobs = agent(&s, "bob", "bobs").await;
    // bob made the agent and this deployment; ana, an admin, made the other one of bob's agent.
    let (made, own) = deployment(&s, "bob", &bobs).await;
    assert_eq!(made, StatusCode::CREATED);
    let (_, admins) = deployment(&s, "ana", &bobs).await;
    // A viewer may not deploy an agent they can see; nobody deploys an agent they cannot.
    assert_eq!(
        deployment(&s, "carol", &bobs).await.0,
        StatusCode::BAD_REQUEST
    );
    let anas = s
        .call(
            "POST",
            &format!("{W}/agents"),
            Some(&token("ana")),
            Some(json!({"name": "draft", "instructions": "x", "tools": []})),
        )
        .await;
    let anas = anas.json()["id"].as_str().expect("agent").to_owned();
    assert_eq!(deployment(&s, "bob", &anas).await.0, StatusCode::NOT_FOUND);

    let one = |d: &Value| format!("{W}/deployments/{}", d["id"].as_str().expect("id"));
    let (own, admins) = (one(&own), one(&admins));

    // The agent's owner sees the admin's deployment and its usage, and changes nothing of it.
    let seen = s
        .call("GET", &admins, Some(&token("bob")), None)
        .await
        .json();
    assert_eq!(
        seen["allowed"],
        json!({"change": false, "approve": false, "limits": false, "keys": false, "usage": true, "delete": false})
    );
    for (method, path, body) in [
        ("PATCH", admins.clone(), Some(json!({"name": "Mine"}))),
        ("POST", format!("{admins}/keys"), None),
        (
            "PUT",
            format!("{admins}/access"),
            Some(json!({"version": 1})),
        ),
        (
            "PUT",
            format!("{admins}/limits"),
            Some(json!({"tokens_per_day": 5, "messages_per_user_per_hour": null})),
        ),
        ("DELETE", format!("{admins}/users/ann"), None),
        ("DELETE", admins.clone(), None),
    ] {
        assert_eq!(
            status(&s, method, &path, "bob", body).await,
            StatusCode::BAD_REQUEST,
            "{method} {path}"
        );
    }
    assert_eq!(
        status(&s, "GET", &format!("{admins}/usage"), "bob", None).await,
        StatusCode::OK
    );

    // Its maker manages it but approves nothing and sets no limits.
    assert_eq!(
        status(&s, "PATCH", &own, "bob", Some(json!({"name": "Portal"}))).await,
        StatusCode::OK
    );
    assert_eq!(
        status(&s, "PATCH", &own, "bob", Some(json!({"on": true}))).await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        status(
            &s,
            "PUT",
            &format!("{own}/access"),
            "bob",
            Some(json!({"version": 1}))
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        status(&s, "GET", &format!("{own}/access?version=1"), "bob", None).await,
        StatusCode::OK
    );
    let limits = Some(json!({"tokens_per_day": 5, "messages_per_user_per_hour": null}));
    assert_eq!(
        status(&s, "PUT", &format!("{own}/limits"), "bob", limits).await,
        StatusCode::BAD_REQUEST
    );
    for _ in 0..2 {
        assert_eq!(
            status(&s, "POST", &format!("{own}/keys"), "bob", None).await,
            StatusCode::CREATED
        );
    }
    assert_eq!(
        status(&s, "POST", &format!("{own}/keys"), "bob", None).await,
        StatusCode::CONFLICT
    );

    // An admin approves only what the version has.
    let wrong = Some(json!({"version": 1, "tools": ["web_search"]}));
    assert_eq!(
        status(&s, "PUT", &format!("{own}/access"), "ana", wrong).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        status(
            &s,
            "PUT",
            &format!("{own}/access"),
            "ana",
            Some(json!({"version": 9}))
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        status(
            &s,
            "PUT",
            &format!("{own}/access"),
            "ana",
            Some(json!({"version": 1}))
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        status(&s, "PATCH", &own, "bob", Some(json!({"on": true}))).await,
        StatusCode::OK
    );
    let all = s.call("GET", &own, Some(&token("ana")), None).await.json();
    assert_eq!(
        all["allowed"]
            .as_object()
            .expect("allowed")
            .values()
            .filter(|v| **v == true)
            .count(),
        6
    );
    assert_eq!(
        (all["state"].as_str(), all["access"]["approved_by"].as_str()),
        (Some("on"), Some("ana"))
    );
    assert!(
        !all.to_string().contains("lzk_"),
        "keys are never shown again"
    );

    // A viewer, or anyone else, is told nothing exists.
    assert_eq!(
        status(&s, "GET", &own, "carol", None).await,
        StatusCode::NOT_FOUND
    );
    let listed = s
        .call(
            "GET",
            &format!("{W}/deployments"),
            Some(&token("carol")),
            None,
        )
        .await
        .json();
    assert!(listed["items"].as_array().expect("items").is_empty());
    let listed = s
        .call(
            "GET",
            &format!("{W}/deployments?agent_id={bobs}"),
            Some(&token("bob")),
            None,
        )
        .await
        .json();
    assert_eq!(listed["items"].as_array().expect("items").len(), 2);
}

/// What the model was told to be in its newest request.
fn told(s: &Server) -> String {
    let requests = s.requests.lock().expect("lock");
    requests.last().expect("a request").messages[0].text.clone()
}

#[tokio::test]
async fn a_deployment_keeps_its_version_until_an_admin_switches_it_and_can_be_rolled_back() {
    let s = server(None).await;
    let d = talker(&s).await;
    let agent = format!("{W}/agents/{}", d.agent);
    let saved = s
        .call(
            "PUT",
            &agent,
            Some(&token("bob")),
            Some(json!({"instructions": "Version two.", "tools": []})),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK);
    s.call(
        "POST",
        &format!("{agent}/publish"),
        Some(&token("bob")),
        Some(json!({"version": 2})),
    )
    .await;
    run(&s, &d, "ann", &said("t", "r1", "m1", "hi")).await;
    assert_eq!(
        told(&s),
        "You help customers.",
        "publishing changes no deployment"
    );

    let access = format!("{W}/deployments/{}/access", d.id);
    s.call(
        "PUT",
        &access,
        Some(&token("ana")),
        Some(json!({"version": 2})),
    )
    .await;
    run(&s, &d, "ann", &said("t", "r2", "m2", "hi")).await;
    assert_eq!(told(&s), "Version two.");
    s.call(
        "PUT",
        &access,
        Some(&token("ana")),
        Some(json!({"version": 1})),
    )
    .await;
    run(&s, &d, "ann", &said("t", "r3", "m3", "hi")).await;
    assert_eq!(told(&s), "You help customers.");
}

async fn state(s: &Server, d: &Deployed) -> (String, Value) {
    let seen = s
        .call(
            "GET",
            &format!("{W}/deployments/{}", d.id),
            Some(&token("ana")),
            None,
        )
        .await
        .json();
    (
        seen["state"].as_str().expect("state").to_owned(),
        seen["off_reason"].clone(),
    )
}

#[tokio::test]
async fn switching_off_withdrawing_and_deleting_stop_what_customers_asked_and_keep_or_remove_it_as_said()
 {
    let gate = Arc::new(Notify::new());
    let s = server_with(Some(gate.clone()), crate::common::Mode::Count).await;
    let d = talker(&s).await;
    let base = format!("{W}/deployments/{}", d.id);
    let path = format!("/api/v1/ag-ui/{}", d.id);

    // An answer under way, and one waiting behind it, stop when it is switched off; the conversation stays.
    let first = said("t", "r1", "m1", "slow");
    let before = asked(&s);
    let slow = agui(&s, &path, &d.key, Some("ann"), &first);
    let off = async {
        answering(&s, before).await;
        let off = s
            .call(
                "PATCH",
                &base,
                Some(&token("bob")),
                Some(json!({"on": false})),
            )
            .await;
        assert_eq!(off.status, StatusCode::OK);
    };
    let (stopped, ()) = tokio::join!(slow, off);
    let stopped = events(&stopped);
    assert_eq!(
        stopped.last().expect("end")["outcome"]["type"],
        "cancelled",
        "{stopped:?}"
    );
    assert_eq!(state(&s, &d).await, ("off".into(), json!("switched_off")));
    s.call(
        "PATCH",
        &base,
        Some(&token("bob")),
        Some(json!({"on": true})),
    )
    .await;
    let back = run(
        &s,
        &d,
        "ann",
        &json!({"threadId": "t", "runId": "r2", "messages": []}),
    )
    .await;
    assert!(
        !back[1]["messages"].as_array().expect("messages").is_empty(),
        "the conversation is kept"
    );

    // Withdrawn, it is off and cannot come back on until approved again.
    assert_eq!(
        status(&s, "DELETE", &format!("{base}/access"), "ana", None).await,
        StatusCode::OK
    );
    assert_eq!(
        state(&s, &d).await,
        ("off".into(), json!("access_withdrawn"))
    );
    assert_eq!(
        status(&s, "PATCH", &base, "bob", Some(json!({"on": true}))).await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        agui(&s, &path, &d.key, Some("ann"), &said("t", "r3", "m3", "hi"))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    s.call(
        "PUT",
        &format!("{base}/access"),
        Some(&token("ana")),
        Some(json!({"version": 1})),
    )
    .await;
    s.call(
        "PATCH",
        &base,
        Some(&token("bob")),
        Some(json!({"on": true})),
    )
    .await;

    // A customer is erased; deleting while an answer is written stops it, and the next try deletes.
    let erased = s
        .call(
            "DELETE",
            &format!("{base}/users/ann"),
            Some(&token("bob")),
            None,
        )
        .await;
    assert_eq!(erased.json()["conversations"], 1, "{}", erased.body);
    let fourth = said("u", "r4", "m4", "slow");
    let before_fourth = asked(&s);
    let busy = agui(&s, &path, &d.key, Some("bo"), &fourth);
    let delete = async {
        answering(&s, before_fourth).await;
        let first = status(&s, "DELETE", &base, "bob", None).await;
        assert_eq!(first, StatusCode::CONFLICT);
    };
    tokio::join!(busy, delete);
    assert_eq!(
        status(&s, "DELETE", &base, "bob", None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        status(&s, "GET", &base, "ana", None).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        agui(&s, &path, &d.key, Some("bo"), &said("u", "r5", "m5", "hi"))
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    // Deleting the agent takes its other deployments off.
    let other = talker(&s).await;
    assert_eq!(
        status(
            &s,
            "DELETE",
            &format!("{W}/agents/{}", other.agent),
            "bob",
            None
        )
        .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        state(&s, &other).await,
        ("off".into(), json!("agent_deleted"))
    );
    gate.notify_waiters();
}

#[tokio::test]
async fn usage_counts_tokens_and_customers_but_never_shows_what_they_said() {
    let s = server(None).await;
    let d = talker(&s).await;
    run(&s, &d, "ann", &said("t", "r1", "m1", "my secret order 42")).await;
    run(&s, &d, "bo", &said("t", "r2", "m2", "hi")).await;
    let usage = s
        .call(
            "GET",
            &format!("{W}/deployments/{}/usage", d.id),
            Some(&token("bob")),
            None,
        )
        .await;
    let usage = usage.json();
    assert_eq!(
        (
            usage["today"]["messages"].as_i64(),
            usage["today"]["users"].as_i64()
        ),
        (Some(2), Some(2))
    );
    assert!(usage["today"]["tokens"].as_i64() > Some(0), "{usage}");
    assert_eq!(usage["days"].as_array().expect("days").len(), 1);
    assert!(!usage.to_string().contains("secret"));
    let bad = s
        .call(
            "GET",
            &format!("{W}/deployments/{}/usage?days=0", d.id),
            Some(&token("bob")),
            None,
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}
