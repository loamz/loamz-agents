#![allow(clippy::expect_used)]
mod common;

use axum::http::StatusCode;
use common::{Mode, server_with, token};
use serde_json::json;

#[tokio::test]
async fn collections_index_and_search_with_source_rights_and_an_agent_tool() {
    let s = server_with(None, Mode::SearchesThenSays).await;
    let ana = token("ana");
    let bob = token("bob");
    let base = "/api/v1/workspaces/w1";
    let collections = format!("{base}/collections");
    let made = s
        .call(
            "POST",
            &collections,
            Some(&ana),
            Some(json!({"name":"Flowers"})),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let collection = made.json();
    let id = collection["id"].as_str().expect("id");
    let one = format!("{collections}/{id}");
    let import = s
        .call(
            "POST",
            &format!("{one}/import"),
            Some(&ana),
            Some(json!({"volume":"v1","path":"flowers"})),
        )
        .await;
    assert_eq!(import.status, StatusCode::CREATED, "{}", import.body);
    assert_eq!(import.json().as_array().expect("documents").len(), 1);
    let search = json!({"question":"tulips"});
    let found = s
        .call(
            "POST",
            &format!("{one}/search"),
            Some(&ana),
            Some(search.clone()),
        )
        .await;
    assert_eq!(found.json()[0]["source"], "flowers/tulips.md");
    let denied = s
        .call(
            "POST",
            &format!("{one}/search"),
            Some(&bob),
            Some(search.clone()),
        )
        .await;
    assert_eq!(denied.json(), json!([]), "{}", denied.body);
    for (workspace, user) in [("w2", &bob), ("w1", &token("outside"))] {
        let answer = s
            .call(
                "POST",
                &format!("/api/v1/workspaces/{workspace}/collections/{id}/search"),
                Some(user),
                Some(search.clone()),
            )
            .await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND);
    }

    let a = s.call("POST", &format!("{base}/agents"), Some(&ana), Some(json!({
        "name": "Botanist", "instructions": "Answer about plants", "tools": ["search_knowledge"],
        "catalogs": ["c1"], "knowledge": [id]
    }))).await;
    assert_eq!(a.status, StatusCode::CREATED, "{}", a.body);
    let a = a.json();
    let thread = s
        .call(
            "POST",
            &format!("{base}/threads"),
            Some(&ana),
            Some(json!({
                "title": "Plants", "agent_id": a["id"]
            })),
        )
        .await;
    assert_eq!(thread.status, StatusCode::CREATED, "{}", thread.body);
    let thread = thread.json();
    let thread = thread["id"].as_str().expect("thread id");
    let sent = s
        .call(
            "POST",
            &format!("{base}/threads/{thread}/messages"),
            Some(&ana),
            Some(json!({"text": "Tell me about tulips"})),
        )
        .await;
    assert!(sent.body.contains("flowers/tulips.md"), "{}", sent.body);
    assert!(sent.body.contains("run.completed"), "{}", sent.body);
}
