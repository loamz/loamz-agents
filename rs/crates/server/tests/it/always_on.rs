//! Always-on agents through the API: who may make, see, write to and change one, what an admin approves, and an agent in a chat that
//! asks one and hears back.
#![allow(clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use axum::http::StatusCode;
use common::{EVENTUAL_TIMEOUT, Mode, Server, eventually, server, server_with, token};
use serde_json::{Value, json};

const BASE: &str = "/api/v1/workspaces/w1";

/// A published agent of ana's.
async fn published_agent(s: &Server) -> String {
    let ana = token("ana");
    let body = json!({"name": "clerk", "instructions": "You keep the stock."});
    let made = s
        .call("POST", &format!("{BASE}/agents"), Some(&ana), Some(body))
        .await;
    let id = made.json()["id"].as_str().expect("agent id").to_owned();
    let publish = format!("{BASE}/agents/{id}/publish");
    s.call("POST", &publish, Some(&ana), Some(json!({"version": 1})))
        .await;
    id
}

async fn always_on(s: &Server, who: &str, agent: &str, title: &str) -> Value {
    let body = json!({"kind": "always_on", "agent_id": agent, "title": title});
    let made = s
        .call(
            "POST",
            &format!("{BASE}/sessions"),
            Some(&token(who)),
            Some(body),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    made.json()
}

async fn visible_to(s: &Server, who: &str) -> usize {
    let listed = s
        .call(
            "GET",
            &format!("{BASE}/sessions?kind=always_on"),
            Some(&token(who)),
            None,
        )
        .await;
    listed.json()["items"].as_array().expect("items").len()
}

#[tokio::test]
async fn an_always_on_agent_is_reached_by_its_audience_and_changed_by_its_owner_and_admins() {
    let s = server(None).await;
    let agent = published_agent(&s).await;
    let made = always_on(&s, "bob", &agent, "Night clerk").await;
    assert_eq!(made["kind"], "always_on");
    assert_eq!(made["title"], "Night clerk");
    assert_eq!(made["always_on"]["owner"], "bob");
    assert_eq!(made["always_on"]["audience"], "owner");
    let id = made["id"].as_str().expect("id").to_owned();
    let one = format!("{BASE}/sessions/{id}");

    // A viewer makes none, and needs a title and an agent to make one at all.
    let viewer = json!({"kind": "always_on", "agent_id": agent, "title": "Mine"});
    let refused = s
        .call(
            "POST",
            &format!("{BASE}/sessions"),
            Some(&token("carol")),
            Some(viewer),
        )
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    let untitled = json!({"kind": "always_on", "agent_id": agent});
    let refused = s
        .call(
            "POST",
            &format!("{BASE}/sessions"),
            Some(&token("bob")),
            Some(untitled),
        )
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    // Its owner and the admins see it; with the audience `owner` nobody else does.
    assert_eq!(
        (
            visible_to(&s, "bob").await,
            visible_to(&s, "ana").await,
            visible_to(&s, "carol").await
        ),
        (1, 1, 0)
    );
    assert_eq!(
        s.call("GET", &one, Some(&token("carol")), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let chats = s
        .call(
            "GET",
            &format!("{BASE}/sessions"),
            Some(&token("bob")),
            None,
        )
        .await;
    assert!(
        chats.json()["items"].as_array().expect("items").is_empty(),
        "it is no chat"
    );

    // Opened to the workspace, everybody may read it and write to it; only its owner and the admins change it.
    let open = json!({"audience": "workspace"});
    assert_eq!(
        s.call("PATCH", &one, Some(&token("carol")), Some(open.clone()))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("PATCH", &one, Some(&token("bob")), Some(open))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(visible_to(&s, "carol").await, 1);
    let said = json!({"text": "How many lamps are left?", "id": "m1"});
    let sent = s
        .call(
            "POST",
            &format!("{one}/messages"),
            Some(&token("carol")),
            Some(said),
        )
        .await;
    assert_eq!(sent.status, StatusCode::ACCEPTED, "{}", sent.body);
    let answered = eventually(EVENTUAL_TIMEOUT, || async {
        let seen = s
            .call("GET", &one, Some(&token("carol")), None)
            .await
            .json();
        let messages = seen["messages"].as_array().expect("messages").clone();
        messages
            .iter()
            .any(|m| m["role"] == "assistant")
            .then_some(seen)
    })
    .await;
    assert_eq!(
        answered["title"], "Night clerk",
        "writing to it does not rename it"
    );

    // Only an admin lets it use its tools, and only a version the agent has.
    let tools = format!("{one}/tool-access");
    let v1 = json!({"version": 1});
    assert_eq!(
        s.call("PUT", &tools, Some(&token("bob")), Some(v1.clone()))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    let missing = json!({"version": 9});
    assert_eq!(
        s.call("PUT", &tools, Some(&token("ana")), Some(missing))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        s.call("PUT", &tools, Some(&token("ana")), Some(v1))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let seen = s.call("GET", &one, Some(&token("bob")), None).await.json();
    assert_eq!(
        (
            seen["always_on"]["tools_approved_version"].clone(),
            seen["always_on"]["tools_approved_by"].clone()
        ),
        (json!(1), json!("ana"))
    );
    // Who may reach it is an admin's decision too: when its owner changes it, the tools go until an admin allows them again.
    let narrow = json!({"audience": "owner"});
    let changed = s
        .call("PATCH", &one, Some(&token("bob")), Some(narrow))
        .await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT);
    let seen = s.call("GET", &one, Some(&token("bob")), None).await.json();
    assert!(
        seen["always_on"].get("tools_approved_version").is_none(),
        "{seen}"
    );
    let allowed = s
        .call(
            "PUT",
            &tools,
            Some(&token("ana")),
            Some(json!({"version": 1})),
        )
        .await;
    assert_eq!(allowed.status, StatusCode::NO_CONTENT);
    let wide = json!({"audience": "workspace"});
    let changed = s.call("PATCH", &one, Some(&token("ana")), Some(wide)).await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT);
    let seen = s.call("GET", &one, Some(&token("bob")), None).await.json();
    assert_eq!(
        seen["always_on"]["tools_approved_version"], 1,
        "an admin's change keeps them"
    );
    let taken_back = s.call("DELETE", &tools, Some(&token("ana")), None).await;
    assert_eq!(taken_back.status, StatusCode::NO_CONTENT);
    let seen = s.call("GET", &one, Some(&token("bob")), None).await.json();
    assert!(seen["always_on"].get("tools_approved_version").is_none());

    // Its owner adds a schedule and switches it off; a member who may read it does neither.
    let triggers = format!("{BASE}/triggers");
    let daily = json!({"always_on_agent_id": id, "schedule": {"cron": "0 9 * * *", "zone": "Europe/Berlin"}, "message": "Count the stock."});
    assert_eq!(
        s.call(
            "POST",
            &triggers,
            Some(&token("carol")),
            Some(daily.clone())
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    let added = s
        .call("POST", &triggers, Some(&token("bob")), Some(daily))
        .await;
    assert_eq!(added.status, StatusCode::CREATED, "{}", added.body);
    assert_eq!(added.json()["schedule"]["zone"], "Europe/Berlin");
    let listed = s
        .call(
            "GET",
            &format!("{triggers}?always_on_agent_id={id}"),
            Some(&token("carol")),
            None,
        )
        .await;
    assert_eq!(listed.json()["items"].as_array().expect("items").len(), 1);
    let off = json!({"paused": true});
    assert_eq!(
        s.call("PATCH", &one, Some(&token("bob")), Some(off))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call("GET", &one, Some(&token("bob")), None).await.json()["always_on"]["paused"],
        true
    );

    // Deleting it takes its triggers with it.
    assert_eq!(
        s.call("DELETE", &one, Some(&token("carol")), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("DELETE", &one, Some(&token("bob")), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call("GET", &one, Some(&token("bob")), None).await.status,
        StatusCode::NOT_FOUND
    );
    let gone = s
        .call(
            "GET",
            &format!("{triggers}?always_on_agent_id={id}"),
            Some(&token("bob")),
            None,
        )
        .await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_agent_in_a_chat_asks_an_always_on_agent_and_hears_back() {
    let s = server_with(None, Mode::AsksAgentThenSays).await;
    let agent = published_agent(&s).await;
    always_on(&s, "bob", &agent, "Stock keeper").await;
    let chat = s
        .call(
            "POST",
            &format!("{BASE}/sessions"),
            Some(&token("bob")),
            None,
        )
        .await;
    let chat = chat.json()["id"].as_str().expect("id").to_owned();
    let one = format!("{BASE}/sessions/{chat}");

    let said = json!({"text": "How many lamps are left?", "id": "m1"});
    let sent = s
        .call(
            "POST",
            &format!("{one}/messages"),
            Some(&token("bob")),
            Some(said),
        )
        .await;
    assert_eq!(sent.status, StatusCode::ACCEPTED, "{}", sent.body);
    let story = eventually(EVENTUAL_TIMEOUT, || async {
        let seen = s.call("GET", &one, Some(&token("bob")), None).await.json();
        let messages = seen["messages"].as_array().expect("messages").clone();
        let texts: Vec<String> = messages
            .iter()
            .map(|m| m["text"].as_str().unwrap_or_default().to_owned())
            .collect();
        let replied = texts.iter().any(|t| t.starts_with("Stock keeper answers:"));
        (replied && seen["state"] == "idle").then_some(texts)
    })
    .await;
    assert!(
        story
            .iter()
            .any(|t| t.starts_with("the tool said: Asked Stock keeper")),
        "{story:?}"
    );
    assert!(
        story.last().expect("said").starts_with("you gave"),
        "{story:?}"
    );

    // Carol may not ask an agent that listens only to its owner: she is not offered the tool.
    let hers = s
        .call(
            "POST",
            &format!("{BASE}/sessions"),
            Some(&token("carol")),
            None,
        )
        .await;
    let hers = hers.json()["id"].as_str().expect("id").to_owned();
    let said = json!({"text": "And the chairs?", "id": "m2"});
    s.call(
        "POST",
        &format!("{BASE}/sessions/{hers}/messages"),
        Some(&token("carol")),
        Some(said),
    )
    .await;
    eventually(EVENTUAL_TIMEOUT, || async {
        let seen = s
            .call(
                "GET",
                &format!("{BASE}/sessions/{hers}"),
                Some(&token("carol")),
                None,
            )
            .await
            .json();
        (seen["state"] == "idle" && seen["messages"].as_array().is_some_and(|m| m.len() > 1))
            .then_some(())
    })
    .await;
    let offered = s
        .requests
        .lock()
        .expect("lock")
        .last()
        .expect("asked")
        .tools
        .iter()
        .any(|t| t.name == "ask_agent");
    assert!(!offered);
}
