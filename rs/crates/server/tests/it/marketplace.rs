//! The marketplace: a read-only catalog everyone in a workspace sees, and each person's own installs.
#![allow(clippy::expect_used)]

use crate::common;

use axum::http::StatusCode;
use common::{Mode, Server, server, server_with_web, token};
use loamz_agents_server::web::Web;
use serde_json::json;

const M: &str = "/api/v1/workspaces/w1/marketplace";
const I: &str = "/api/v1/workspaces/w1/me/installs";

#[tokio::test]
async fn the_catalog_is_listed_narrowed_and_read_one_by_one() {
    let s = server(None).await;
    let bob = token("bob");
    let all = s.call("GET", M, Some(&bob), None).await.json();
    assert!(all["items"].as_array().expect("items").len() > 40);
    assert!(
        all["categories"]
            .as_array()
            .expect("categories")
            .contains(&json!("Research"))
    );
    // A skill's full instructions come with the single listing, not the list.
    let skill = all["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["id"] == "api-testing")
        .expect("skill");
    assert_eq!(skill["instructions"], "");
    let one = s
        .call("GET", &format!("{M}/api-testing"), Some(&bob), None)
        .await
        .json();
    assert!(
        one["instructions"]
            .as_str()
            .expect("text")
            .starts_with("# API Testing")
    );

    let tools = s
        .call("GET", &format!("{M}?kind=tool&sort=name"), Some(&bob), None)
        .await
        .json();
    let names: Vec<_> = tools["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|i| i["name"].as_str().expect("name").to_lowercase())
        .collect();
    assert!(names.len() > 3 && names.windows(2).all(|w| w[0] <= w[1]));
    let found = s
        .call("GET", &format!("{M}?q=wikipedia"), Some(&bob), None)
        .await
        .json();
    let ids: Vec<_> = found["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|i| i["id"].clone())
        .collect();
    assert!(ids.contains(&json!("wikipedia")) && ids.len() < 5);
    assert_eq!(
        s.call("GET", &format!("{M}/nothing"), Some(&bob), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("GET", M, None, None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        s.call("GET", &format!("{M}?kind=nonsense"), Some(&bob), None)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn a_person_adds_changes_and_removes_items_and_nobody_else_sees_them() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    // Writing and deleting start as ask; the person may choose otherwise, and a group the item does not have is ignored.
    let put = s
        .call(
            "PUT",
            &format!("{I}/documents"),
            Some(&ana),
            Some(json!({"permissions": {"delete": "block"}})),
        )
        .await;
    assert_eq!(put.status, StatusCode::OK);
    assert_eq!(
        put.json()["permissions"],
        json!({"read": "allow", "write": "ask", "delete": "block"})
    );
    let no_body = s
        .call("PUT", &format!("{I}/web-search"), Some(&ana), None)
        .await;
    assert_eq!(no_body.json()["permissions"], json!({"read": "allow"}));

    let patched = s
        .call(
            "PATCH",
            &format!("{I}/documents"),
            Some(&ana),
            Some(json!({"enabled": false, "permissions": {"write": "allow", "bogus": "x"}})),
        )
        .await;
    assert_eq!(patched.status, StatusCode::BAD_REQUEST);
    let patched = s
        .call(
            "PATCH",
            &format!("{I}/documents"),
            Some(&ana),
            Some(json!({"enabled": false, "permissions": {"write": "allow"}})),
        )
        .await
        .json();
    assert_eq!(
        (patched["enabled"].clone(), patched["permissions"].clone()),
        (
            json!(false),
            json!({"read": "allow", "write": "allow", "delete": "block"})
        )
    );
    let mine = s.call("GET", I, Some(&ana), None).await.json();
    assert_eq!(
        mine["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|i| i["id"].clone())
            .collect::<Vec<_>>(),
        [json!("documents"), json!("web-search")]
    );
    assert_eq!(
        s.call("GET", I, Some(&bob), None).await.json()["items"],
        json!([])
    );
    assert_eq!(
        s.call(
            "PATCH",
            &format!("{I}/documents"),
            Some(&bob),
            Some(json!({"enabled": true}))
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );

    assert_eq!(
        s.call("DELETE", &format!("{I}/web-search"), Some(&ana), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call("DELETE", &format!("{I}/web-search"), Some(&ana), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("PUT", &format!("{I}/nothing"), Some(&ana), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn an_item_that_needs_an_account_is_refused_and_a_plugin_adds_what_it_bundles() {
    let s = server(None).await;
    let ana = token("ana");
    let all = s.call("GET", M, Some(&ana), None).await.json();
    let items = all["items"].as_array().expect("items");
    let needs = items
        .iter()
        .find(|i| i["needs"].is_string())
        .expect("a connector that needs an account");
    let refused = s
        .call(
            "PUT",
            &format!("{I}/{}", needs["id"].as_str().expect("id")),
            Some(&ana),
            None,
        )
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    let plugin = items
        .iter()
        .find(|i| i["kind"] == "plugin" && i["includes"].as_array().is_some_and(|a| a.len() > 1))
        .expect("a plugin");
    let id = plugin["id"].as_str().expect("id");
    assert_eq!(
        s.call("PUT", &format!("{I}/{id}"), Some(&ana), None)
            .await
            .status,
        StatusCode::OK
    );
    let mine = s.call("GET", I, Some(&ana), None).await.json();
    let have: Vec<_> = mine["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|i| i["id"].as_str().expect("id").to_owned())
        .collect();
    for inner in plugin["includes"].as_array().expect("includes") {
        let inner = inner.as_str().expect("id");
        let kind = items.iter().find(|i| i["id"] == inner).expect("bundled")["kind"].clone();
        assert_eq!(
            have.contains(&inner.to_owned()),
            kind != "connector",
            "{inner}"
        );
    }
}

/// What the model was given for the person's first message in a new plain conversation.
async fn first_request(s: &Server, who: &str) -> (Vec<String>, Option<String>) {
    let caller = token(who);
    let thread = s
        .call(
            "POST",
            "/api/v1/workspaces/w1/threads",
            Some(&caller),
            Some(json!({"title": "t"})),
        )
        .await
        .json();
    let id = thread["id"].as_str().expect("thread").to_owned();
    let said = s
        .call(
            "POST",
            &format!("/api/v1/workspaces/w1/threads/{id}/messages"),
            Some(&caller),
            Some(json!({"text": "hello"})),
        )
        .await;
    assert_eq!(said.status, StatusCode::OK, "{}", said.body);
    let requests = s.requests.lock().expect("requests");
    let request = requests.last().expect("a request");
    let tools = request.tools.iter().map(|t| t.name.clone()).collect();
    let system = request
        .messages
        .first()
        .filter(|m| m.role == loamz_agents_kernel::Role::System)
        .map(|m| m.text.clone());
    (tools, system)
}

#[tokio::test]
async fn what_a_person_switched_on_is_what_the_plain_assistant_has() {
    let s = server_with_web(Mode::Count, Web::enabled(false, None)).await;
    let (ana, bob) = (token("ana"), token("bob"));
    assert_eq!(first_request(&s, "bob").await, (vec![], None));

    s.call("PUT", &format!("{I}/api-testing"), Some(&ana), None)
        .await;
    s.call("PUT", &format!("{I}/read-page"), Some(&ana), None)
        .await;
    s.call("PUT", &format!("{I}/wikipedia"), Some(&ana), None)
        .await;
    let (tools, system) = first_request(&s, "ana").await;
    let mut tools = tools;
    tools.sort();
    assert_eq!(tools, ["use_skill", "web_fetch"]);
    assert!(system.expect("skills are listed").contains("API testing"));
    // Someone else's installs are not hers.
    assert_eq!(first_request(&s, "bob").await, (vec![], None));
    assert_eq!(
        s.call("GET", I, Some(&bob), None).await.json()["items"],
        json!([])
    );

    // Switched off, or left to ask, it is not given: a chat has no place to ask yet.
    s.call(
        "PATCH",
        &format!("{I}/api-testing"),
        Some(&ana),
        Some(json!({"enabled": false})),
    )
    .await;
    s.call(
        "PATCH",
        &format!("{I}/read-page"),
        Some(&ana),
        Some(json!({"permissions": {"read": "ask"}})),
    )
    .await;
    assert_eq!(first_request(&s, "ana").await, (vec![], None));
}
