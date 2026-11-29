//! What a workspace may spend: an admin sets it, everyone sees it, and a run that would pass it is refused before it starts.
#![allow(clippy::expect_used, clippy::too_many_lines)]

mod common;

use axum::http::StatusCode;
use common::{server, token};
use serde_json::json;

const B: &str = "/api/v1/workspaces/w1/budget";
const W: &str = "/api/v1/workspaces/w1/threads";

#[tokio::test]
async fn a_workspace_over_its_budget_is_refused_until_the_limit_is_raised() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let none = s.call("GET", B, Some(&bob), None).await.json();
    assert_eq!(none["limit_tokens"], json!(null));
    assert_eq!(none["used_tokens"], 0);
    assert_eq!(none["window_days"], 30);

    // Only an admin sets it, and only a positive number.
    let set = |who: &str, limit: serde_json::Value| {
        let who = who.to_owned();
        let s = &s;
        async move {
            s.call("PUT", B, Some(&who), Some(json!({"limit_tokens": limit})))
                .await
        }
    };
    assert_eq!(set(&bob, json!(5000)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(set(&ana, json!(0)).await.status, StatusCode::BAD_REQUEST);
    // A little more than one run holds back (the tests' server reserves 1000), so the second is refused once the first has spent.
    let made = set(&ana, json!(1001)).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(made.json()["limit_tokens"], 1001);

    let thread = async |who: &str| {
        s.call("POST", W, Some(who), None).await.json()["id"]
            .as_str()
            .expect("id")
            .to_owned()
    };
    let say = async |who: &str, id: &str| {
        s.call(
            "POST",
            &format!("{W}/{id}/messages"),
            Some(who),
            Some(json!({"text": "hello"})),
        )
        .await
    };
    let (a, b) = (thread(&bob).await, thread(&bob).await);
    assert_eq!(say(&bob, &a).await.status, StatusCode::OK);
    let seen = s.call("GET", B, Some(&bob), None).await.json();
    assert!(seen["used_tokens"].as_i64().expect("used") > 0);
    let refused = say(&bob, &b).await;
    assert_eq!(
        refused.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        refused.body
    );
    assert_eq!(refused.json()["status"], 429);

    // Raised, it runs; taken away, there is no limit.
    set(&ana, json!(100_000)).await;
    assert_eq!(say(&bob, &b).await.status, StatusCode::OK);
    let cleared = set(&ana, json!(null)).await;
    assert_eq!(cleared.json()["limit_tokens"], json!(null));
    assert_eq!(say(&bob, &a).await.status, StatusCode::OK);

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
    assert_eq!(actions, ["budget.set", "budget.set", "budget.clear"]);
}
