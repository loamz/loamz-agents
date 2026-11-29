//! Without Loamz Data: its own workspaces and members, agents, chat, knowledge and workflows, and not one call to Data.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::http::StatusCode;
use common::{Mode, standalone, token};
use serde_json::{Value, json};

#[tokio::test]
async fn a_server_without_data_has_its_own_workspaces_and_never_calls_data() {
    let s = standalone(Mode::SearchesThenSays).await;
    let (ana, bob, carol) = (token("ana"), token("bob"), token("carol"));
    let me = s.call("GET", "/api/v1/me", Some(&ana), None).await.json();
    assert_eq!(
        (
            me["subject"].clone(),
            me["standalone"].clone(),
            me["may_create_workspaces"].clone()
        ),
        (json!("ana"), json!(true), json!(true))
    );

    // Only the installation's admin makes a workspace; its name is taken once.
    let make = async |who: &str| {
        s.call(
            "POST",
            "/api/v1/workspaces",
            Some(who),
            Some(json!({"name": "Team"})),
        )
        .await
    };
    assert_eq!(make(&bob).await.status, StatusCode::BAD_REQUEST);
    let made = make(&ana).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let ws = made.json()["id"].as_str().expect("id").to_owned();
    assert_eq!(make(&ana).await.status, StatusCode::CONFLICT);
    let base = format!("/api/v1/workspaces/{ws}");

    // Nobody but its members finds it.
    assert_eq!(
        s.call("GET", &base, Some(&bob), None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("GET", &format!("{base}/agents"), Some(&bob), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let put = async |who: &str, subject: &str, role: &str| {
        s.call(
            "PUT",
            &format!("{base}/members/{subject}"),
            Some(who),
            Some(json!({"role": role})),
        )
        .await
        .status
    };
    assert_eq!(put(&bob, "bob", "admin").await, StatusCode::NOT_FOUND);
    assert_eq!(put(&ana, "bob", "owner").await, StatusCode::BAD_REQUEST);
    assert_eq!(put(&ana, "bob", "member").await, StatusCode::NO_CONTENT);
    assert_eq!(put(&ana, "carol", "viewer").await, StatusCode::NO_CONTENT);
    let mine: Value = s
        .call("GET", "/api/v1/workspaces", Some(&bob), None)
        .await
        .json();
    assert_eq!(mine["items"][0]["name"], "Team");
    assert_eq!(mine["items"][0]["role"], "member");
    // A workspace keeps an admin.
    assert_eq!(put(&ana, "ana", "member").await, StatusCode::CONFLICT);
    assert_eq!(
        s.call("DELETE", &format!("{base}/members/ana"), Some(&ana), None)
            .await
            .status,
        StatusCode::CONFLICT
    );

    // Data's tools are not there to give.
    let tools = s
        .call("GET", &format!("{base}/tools"), Some(&bob), None)
        .await;
    assert!(!tools.body.contains("query"), "{}", tools.body);
    assert!(tools.body.contains("search_knowledge"));
    for bad in [
        json!({"name": "a", "instructions": "x", "tools": ["query"]}),
        json!({"name": "a", "instructions": "x", "catalogs": ["c1"]}),
    ] {
        let refused = s
            .call("POST", &format!("{base}/agents"), Some(&bob), Some(bad))
            .await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    }

    // Knowledge from pasted text, searched by an agent in a conversation.
    let collection = s
        .call(
            "POST",
            &format!("{base}/collections"),
            Some(&bob),
            Some(json!({"name": "Flowers"})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("collection")
        .to_owned();
    let added = s
        .call(
            "POST",
            &format!("{base}/collections/{collection}/documents"),
            Some(&bob),
            Some(json!({"source": "notes", "text": "Red tulips bloom in spring."})),
        )
        .await;
    assert_eq!(added.status, StatusCode::CREATED, "{}", added.body);
    let imported = s
        .call(
            "POST",
            &format!("{base}/collections/{collection}/import"),
            Some(&bob),
            Some(json!({"volume": "v1", "path": ""})),
        )
        .await;
    assert_eq!(
        imported.status,
        StatusCode::BAD_REQUEST,
        "{}",
        imported.body
    );
    let agent = s
        .call(
            "POST",
            &format!("{base}/agents"),
            Some(&bob),
            Some(json!({"name": "botanist", "instructions": "Plants.", "tools": ["search_knowledge"], "knowledge": [collection]})),
        )
        .await;
    assert_eq!(agent.status, StatusCode::CREATED, "{}", agent.body);
    let thread = s
        .call(
            "POST",
            &format!("{base}/threads"),
            Some(&bob),
            Some(json!({"agent_id": agent.json()["id"]})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("thread")
        .to_owned();
    let said = s
        .call(
            "POST",
            &format!("{base}/threads/{thread}/messages"),
            Some(&bob),
            Some(json!({"text": "tulips?"})),
        )
        .await;
    assert!(said.body.contains("Red tulips"), "{}", said.body);
    assert!(said.body.contains("run.completed"), "{}", said.body);

    // A viewer reads and does not build.
    assert_eq!(
        s.call(
            "POST",
            &format!("{base}/agents"),
            Some(&carol),
            Some(json!({"name": "c", "instructions": "x"}))
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    // Taken out, bob finds nothing.
    assert_eq!(
        s.call("DELETE", &format!("{base}/members/bob"), Some(&ana), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call("GET", &format!("{base}/threads/{thread}"), Some(&bob), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // Erasing a person takes them out of the workspace too.
    let erased = s
        .call(
            "POST",
            &format!("{base}/erasures"),
            Some(&ana),
            Some(json!({"subject": "carol"})),
        )
        .await;
    assert_eq!(erased.status, StatusCode::OK, "{}", erased.body);
    assert_eq!(
        s.call("GET", &base, Some(&carol), None).await.status,
        StatusCode::NOT_FOUND
    );
    let trail = s
        .call("GET", &format!("{base}/audit?limit=500"), Some(&ana), None)
        .await;
    for action in ["workspace.create", "member.set", "member.remove"] {
        assert!(trail.body.contains(action), "{action}: {}", trail.body);
    }

    // Not one call to Data, and no token exchanged for it.
    let asked: Vec<_> = s
        .seen
        .lock()
        .expect("seen")
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert!(asked.is_empty(), "{asked:?}");
    assert!(s.exchanges.lock().expect("exchanges").is_empty());
}

#[tokio::test]
async fn with_data_the_servers_own_workspace_routes_are_not_there() {
    let s = common::server(None).await;
    let ana = token("ana");
    let me = s.call("GET", "/api/v1/me", Some(&ana), None).await.json();
    assert_eq!(me["standalone"], false);
    assert_eq!(me["may_create_workspaces"], false);
    for (method, path) in [
        ("GET", "/api/v1/workspaces"),
        ("GET", "/api/v1/workspaces/w1/members"),
    ] {
        assert_eq!(
            s.call(method, path, Some(&ana), None).await.status,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}
