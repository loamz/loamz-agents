#![allow(clippy::expect_used)]

use crate::common;

use std::sync::Arc;

use common::{Mode, Server, server, server_with_web, token};
use loamz_agents_kernel::web::{SearchError, SearchHit, SearchProvider};
use loamz_agents_server::web::Web;
use serde_json::{Value, json};

const BASE: &str = "/api/v1/workspaces/w1";

struct FixtureSearch;

#[async_trait::async_trait]
impl SearchProvider for FixtureSearch {
    async fn search(&self, query: &str, limit: u8) -> Result<Vec<SearchHit>, SearchError> {
        assert_eq!((query, limit), ("public statistics", 3));
        Ok(vec![SearchHit {
            title: "Public dataset".into(),
            url: "https://example.org/stats".into(),
            excerpt: "Auditable public result".into(),
        }])
    }
}

async fn names(s: &Server) -> Vec<String> {
    let reply = s
        .call("GET", &format!("{BASE}/tools"), Some(&token("ana")), None)
        .await;
    assert_eq!(reply.status, 200);
    reply.json()["items"]
        .as_array()
        .expect("tool list")
        .iter()
        .filter_map(|item| item["name"].as_str().map(str::to_owned))
        .filter(|name| name.starts_with("web_"))
        .collect()
}

#[tokio::test]
async fn tools_follow_operator_settings_and_selected_search_runs_through_the_model() {
    let off = server(None).await;
    assert!(names(&off).await.is_empty());
    let denied = off
        .call(
            "POST",
            &format!("{BASE}/agents"),
            Some(&token("ana")),
            Some(json!({"name": "Disabled", "instructions": "Search", "tools": ["web_fetch"]})),
        )
        .await;
    assert_eq!(denied.status, 400);

    let no_key = server_with_web(Mode::Count, Web::enabled(false, None)).await;
    assert_eq!(names(&no_key).await, ["web_fetch"]);
    let active = server_with_web(
        Mode::WebSearchThenSays,
        Web::enabled(false, Some(Arc::new(FixtureSearch))),
    )
    .await;
    assert_eq!(names(&active).await, ["web_fetch", "web_search"]);
    let caller = token("ana");
    let agent = active.call("POST", &format!("{BASE}/agents"), Some(&caller),
        Some(json!({"name": "Web research", "instructions": "Search only public datasets.", "tools": ["web_search"]}))).await;
    assert_eq!(agent.status, 201, "{}", agent.body);
    let thread = active
        .call(
            "POST",
            &format!("{BASE}/threads"),
            Some(&caller),
            Some(json!({"title": "Sources", "agent_id": agent.json()["id"]})),
        )
        .await;
    assert_eq!(thread.status, 201, "{}", thread.body);
    let thread = thread.json();
    let id = thread["id"].as_str().expect("thread");
    let answer = active
        .call(
            "POST",
            &format!("{BASE}/threads/{id}/messages"),
            Some(&caller),
            Some(json!({"text": "Find a public dataset."})),
        )
        .await;
    assert!(
        answer.body.contains("https://example.org/stats"),
        "{}",
        answer.body
    );
    assert!(answer.body.contains("run.completed"));
    let requests = active.requests.lock().expect("requests");
    let tools: Vec<_> = requests[0]
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    assert_eq!(tools, ["web_search"]);
    let text = &requests[1].messages.last().expect("tool answer").text;
    let result: Value = serde_json::from_str(text).expect("answer JSON");
    assert_eq!(result["results"][0]["excerpt"], "Auditable public result");
}
