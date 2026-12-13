//! The API end to end through the router: who may do what, and how agents are made and published.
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
use common::{
    expired_token, server, token, token_for_another_audience, token_signed_by_another_key,
};
use serde_json::json;

const W: &str = "/api/v1/workspaces/w1/sessions";

#[tokio::test]
async fn a_call_without_a_valid_token_is_refused_as_a_problem() {
    let s = server(None).await;
    for token in [
        None,
        Some("garbage".to_owned()),
        Some(token_for_another_audience("ana")),
        Some(token_signed_by_another_key("ana")),
        Some(expired_token("ana")),
    ] {
        let r = s.call("GET", W, token.as_deref(), None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{token:?}");
        assert_eq!(r.content_type, "application/problem+json");
        assert_eq!(r.json()["status"], 401);
    }
}

#[tokio::test]
async fn someone_who_does_not_belong_to_the_workspace_finds_nothing_and_the_token_is_exchanged_for_data()
 {
    let s = server(None).await;
    let dave = token("dave");
    for (method, path) in [
        ("GET", W.to_owned()),
        ("POST", W.to_owned()),
        ("GET", "/api/v1/workspaces/w1/agents".to_owned()),
    ] {
        assert_eq!(
            s.call(method, &path, Some(&dave), None).await.status,
            StatusCode::NOT_FOUND,
            "{method} {path}"
        );
    }
    // bob belongs to w1 and w2 but not w3.
    assert_eq!(
        s.call(
            "GET",
            "/api/v1/workspaces/w3/sessions",
            Some(&token("bob")),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            "GET",
            "/api/v1/workspaces/w2/sessions",
            Some(&token("bob")),
            None
        )
        .await
        .status,
        StatusCode::OK
    );
    let forms = s.exchanges.lock().expect("lock").clone();
    let form = forms.first().expect("an exchange");
    assert_eq!(
        form["grant_type"],
        "urn:ietf:params:oauth:grant-type:token-exchange"
    );
    assert_eq!(form["audience"], "loamz-data");
    assert_eq!(form["client_id"], "loamz-agents");
    assert!(!form["subject_token"].is_empty());
}

const A: &str = "/api/v1/workspaces/w1/agents";

fn definition() -> serde_json::Value {
    json!({"name": "analyst", "instructions": "You answer questions about sales.", "tools": ["query"], "catalogs": ["c1"]})
}

#[tokio::test]
async fn an_agent_is_made_versioned_published_and_seen_by_the_workspace_only_when_published() {
    let s = server(None).await;
    let (ana, bob, carol) = (token("ana"), token("bob"), token("carol"));
    // A viewer cannot make agents; a bad definition is refused.
    assert_eq!(
        s.call("POST", A, Some(&carol), Some(definition()))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    for bad in [
        json!({"name": "", "instructions": "x"}),
        json!({"name": "a", "instructions": ""}),
        json!({"name": "a", "instructions": "x", "tools": ["rm"]}),
        json!({"name": "a", "instructions": "x", "catalogs": ["a,b"]}),
    ] {
        assert_eq!(
            s.call("POST", A, Some(&ana), Some(bad)).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    let made = s.call("POST", A, Some(&ana), Some(definition())).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let id = made.json()["id"].as_str().expect("id").to_owned();
    assert_eq!(
        (
            made.json()["mine"].clone(),
            made.json()["published_version"].clone(),
            made.json()["latest_version"].clone()
        ),
        (json!(true), json!(0), json!(1))
    );
    assert_eq!(
        s.call("POST", A, Some(&bob), Some(definition()))
            .await
            .status,
        StatusCode::CONFLICT,
        "the name is taken"
    );
    // Unpublished: another member does not see it at all.
    assert!(
        s.call("GET", A, Some(&bob), None).await.json()["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    assert_eq!(
        s.call("GET", &format!("{A}/{id}"), Some(&bob), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // A new version changes nothing for the workspace until it is published; only the maker saves versions.
    let mut v2 = definition();
    v2["instructions"] = json!("Be brief.");
    assert_eq!(
        s.call("PUT", &format!("{A}/{id}"), Some(&ana), Some(v2))
            .await
            .json()["version"],
        2
    );
    assert_eq!(
        s.call(
            "POST",
            &format!("{A}/{id}/publish"),
            Some(&ana),
            Some(json!({"version": 1}))
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call(
            "POST",
            &format!("{A}/{id}/publish"),
            Some(&ana),
            Some(json!({"version": 9}))
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    let seen_by_bob = s
        .call("GET", &format!("{A}/{id}"), Some(&bob), None)
        .await
        .json();
    assert_eq!(seen_by_bob["mine"], false);
    assert_eq!(
        seen_by_bob["latest_version"], 1,
        "what is newer than the published one is the maker's"
    );
    assert_eq!(
        seen_by_bob["versions"].as_array().expect("versions").len(),
        1
    );
    assert_eq!(
        s.call("GET", &format!("{A}/{id}"), Some(&ana), None)
            .await
            .json()["versions"]
            .as_array()
            .expect("versions")
            .len(),
        2
    );
    assert_eq!(
        s.call("PUT", &format!("{A}/{id}"), Some(&bob), Some(definition()))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        s.call("DELETE", &format!("{A}/{id}"), Some(&bob), None)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    // Another workspace does not see it by id either.
    assert_eq!(
        s.call(
            "GET",
            &format!("/api/v1/workspaces/w2/agents/{id}"),
            Some(&bob),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("DELETE", &format!("{A}/{id}"), Some(&ana), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call("GET", &format!("{A}/{id}"), Some(&ana), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}
