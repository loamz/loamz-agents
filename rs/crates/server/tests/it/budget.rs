//! What a workspace may spend: an admin sets it, everyone sees it, and a run that would pass it is refused before it starts.
#![allow(clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use axum::http::StatusCode;
use common::{server, token};
use serde_json::json;

const B: &str = "/api/v1/workspaces/w1/budget";
const W: &str = "/api/v1/workspaces/w1";

#[tokio::test]
async fn a_workspace_over_its_budget_is_refused_until_the_limit_is_raised() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let none = s.call("GET", B, Some(&bob), None).await.json();
    let windows: Vec<_> = none["windows"]
        .as_array()
        .expect("windows")
        .iter()
        .map(|w| {
            (
                w["window"].clone(),
                w["hours"].clone(),
                w["limit_tokens"].clone(),
                w["used_tokens"].clone(),
            )
        })
        .collect();
    assert_eq!(
        windows,
        [("5h", 5), ("week", 168), ("month", 720)].map(|(w, h)| (
            json!(w),
            json!(h),
            json!(null),
            json!(0)
        ))
    );

    // Only an admin sets it, and only a positive number.
    let set = |who: &str, window: &str, limit: serde_json::Value| {
        let who = who.to_owned();
        let path = format!("{B}/{window}");
        let s = &s;
        async move {
            s.call(
                "PUT",
                &path,
                Some(&who),
                Some(json!({"limit_tokens": limit})),
            )
            .await
        }
    };
    assert_eq!(
        set(&bob, "5h", json!(5000)).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        set(&ana, "year", json!(5000)).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        set(&ana, "5h", json!(0)).await.status,
        StatusCode::BAD_REQUEST
    );
    // The other windows are wide: the narrow one alone must refuse.
    set(&ana, "5h", json!(100_000)).await;
    set(&ana, "month", json!(100_000)).await;
    let made = set(&ana, "week", json!(100_000)).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    for window in made.json()["windows"].as_array().expect("windows") {
        assert_eq!(window["limit_tokens"], 100_000);
    }

    let chat = s.chat(W, &bob, json!({})).await;
    let say = async || s.say(&chat, &bob, json!({"text": "hello"})).await;
    let answered = async || {
        let said = say().await;
        assert!(said.body.contains("run.completed"), "{}", said.body);
    };
    answered().await;
    let seen = s.call("GET", B, Some(&bob), None).await.json();
    for window in seen["windows"].as_array().expect("windows") {
        assert!(window["used_tokens"].as_i64().expect("used") > 0, "{seen}");
    }

    // All used: a message is not even taken.
    set(&ana, "week", json!(1)).await;
    let refused = say().await;
    assert_eq!(
        refused.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        refused.body
    );
    assert_eq!(refused.json()["status"], 429);
    // Its own type, so a client knows waiting will not help.
    assert_eq!(
        refused.json()["type"],
        "https://loamz.com/problems/quota-exceeded"
    );
    assert!(
        refused.body.contains("7-day token limit"),
        "{}",
        refused.body
    );
    // Something is left, but not enough for an answer: the message is taken, and the stream says why it is not answered.
    set(&ana, "week", json!(1000)).await;
    let failed = say().await.events().pop().expect("an event");
    assert_eq!(failed.0, "run.failed");
    let reason = failed.1["reason"].as_str().expect("reason");
    assert!(reason.contains("7-day token limit"), "{reason}");

    // Raised, it runs; taken away, there is no limit.
    set(&ana, "week", json!(100_000)).await;
    answered().await;
    let cleared = set(&ana, "week", json!(null)).await;
    assert_eq!(cleared.json()["windows"][1]["limit_tokens"], json!(null));
    assert_eq!(cleared.json()["windows"][2]["limit_tokens"], 100_000);
    answered().await;

    // Setting it is in the trail.
    let trail = s
        .call("GET", "/api/v1/workspaces/w1/audit", Some(&ana), None)
        .await;
    let actions: Vec<_> = trail.json()["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|e| e["action"].as_str().expect("a").to_owned())
        .filter(|a| a.starts_with("budget."))
        .collect();
    assert_eq!(
        actions,
        [
            "budget.set",
            "budget.set",
            "budget.set",
            "budget.set",
            "budget.set",
            "budget.set",
            "budget.clear"
        ]
    );
}
