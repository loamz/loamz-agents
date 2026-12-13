//! Workflows whose agents use tools: only in a version an admin approved, with the agents as they were then, with the secret of the
//! connection, and never as the person who started the run.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

use crate::common;

use std::sync::Arc;

use axum::http::StatusCode;
use common::{
    DATA_CONNECTION, EVENTUAL_TIMEOUT, Mode, Server, Vault, eventually, server_with_vault, token,
};
use serde_json::{Value, json};

use crate::fake_data::PRINCIPAL;

const BASE: &str = "/api/v1/workspaces/w1";

/// Runs the workflow as bob and returns what its step answered.
async fn run(s: &Server, workflow: &str) -> String {
    let bob = token("bob");
    let started = s
        .call(
            "POST",
            &format!("{BASE}/workflows/{workflow}/runs"),
            Some(&bob),
            Some(json!({})),
        )
        .await;
    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    let id = started.json()["id"].as_str().expect("run").to_owned();
    eventually(EVENTUAL_TIMEOUT, || async {
        let v = s
            .call(
                "GET",
                &format!("{BASE}/workflow-runs/{id}"),
                Some(&bob),
                None,
            )
            .await
            .json();
        if v["state"] == "succeeded" {
            return Some(v["steps"][0]["output"].as_str().expect("output").to_owned());
        }
        assert_ne!(v["state"], "failed", "{v}");
        None
    })
    .await
}

fn statements(s: &Server) -> Vec<(String, Option<String>)> {
    s.seen
        .lock()
        .expect("seen")
        .iter()
        .filter(|r| r.path == "/sql/statements")
        .map(|r| (r.authorization.clone(), r.catalogs.clone()))
        .collect()
}

#[tokio::test]
async fn a_workflow_uses_tools_only_in_an_approved_version_and_with_the_secret_of_the_connection() {
    let vault = Arc::new(Vault::default());
    let s = server_with_vault(Mode::QueriesThenSays, &vault).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let agent = s
        .call(
            "POST",
            &format!("{BASE}/agents"),
            Some(&ana),
            Some(json!({"name": "reader", "instructions": "You read.", "tools": ["loamz-data.query"], "connections": {"loamz-data": ["c1"]}})),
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
    let workflow = s
        .call(
            "POST",
            &format!("{BASE}/workflows"),
            Some(&ana),
            Some(json!({"name": "count", "definition": {"steps": [
                {"id": "count", "kind": "agent", "agent_id": agent, "prompt": "Count the sales."}
            ]}})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("workflow")
        .to_owned();
    s.call(
        "POST",
        &format!("{BASE}/workflows/{workflow}/publish"),
        Some(&ana),
        Some(json!({"version": 1})),
    )
    .await;
    let connection = format!("{BASE}/connections/{DATA_CONNECTION}");
    let access = format!("{BASE}/workflows/{workflow}/versions/1/tool-access");

    // Nobody approved it: the step answers without tools.
    assert!(!run(&s, &workflow).await.starts_with("the data said"));

    // Only an admin gives the connection a secret, and only a token that Data takes for this workspace.
    let set = async |who: &str, secret: &str| {
        let secret = Some(json!({"secret": secret}));
        s.call("PATCH", &connection, Some(who), secret).await
    };
    assert_eq!(set(&bob, "lsp_w1").await.status, StatusCode::NOT_FOUND);
    for bad in ["not-a-principal", "lsp_someone_else"] {
        assert_eq!(
            set(&ana, bad).await.status,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    assert!(vault.secrets().is_empty());
    let made = set(&ana, PRINCIPAL).await;
    assert_eq!(made.status, StatusCode::NO_CONTENT, "{}", made.body);
    let shown = s.call("GET", &connection, Some(&bob), None).await;
    assert_eq!(shown.json()["has_secret"], true);
    assert!(!shown.body.contains(PRINCIPAL));

    // The secret alone reads nothing: the version is not approved.
    assert!(!run(&s, &workflow).await.starts_with("the data said"));
    assert!(statements(&s).is_empty());

    // Only an admin approves, and sees what would be pinned first.
    assert_eq!(
        s.call("PUT", &access, Some(&bob), None).await.status,
        StatusCode::NOT_FOUND
    );
    let before: Value = s.call("GET", &access, Some(&ana), None).await.json();
    assert_eq!(before["approved"], false);
    assert_eq!(before["agents"][0]["version"], 1);
    assert_eq!(
        before["agents"][0]["connections"],
        json!({"loamz-data": ["c1"]})
    );
    let approved = s.call("PUT", &access, Some(&ana), None).await;
    assert_eq!(approved.status, StatusCode::OK, "{}", approved.body);
    assert_eq!(approved.json()["approved"], true);

    // Approved: it reads as the service principal, never as the person who started it, within the agent's catalogs.
    assert!(run(&s, &workflow).await.starts_with("the data said"));
    assert_eq!(
        statements(&s),
        [(format!("Bearer {PRINCIPAL}"), Some("c1".to_owned()))]
    );

    // The agent changes; the approved version keeps the agent as it was.
    s.call(
        "PUT",
        &format!("{BASE}/agents/{agent}"),
        Some(&ana),
        Some(json!({"instructions": "Something else.", "tools": []})),
    )
    .await;
    s.call(
        "POST",
        &format!("{BASE}/agents/{agent}/publish"),
        Some(&ana),
        Some(json!({"version": 2})),
    )
    .await;
    assert!(run(&s, &workflow).await.starts_with("the data said"));
    assert_eq!(statements(&s).len(), 2);

    // Taken back: no tools again.
    assert_eq!(
        s.call("DELETE", &access, Some(&bob), None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("DELETE", &access, Some(&ana), None).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(!run(&s, &workflow).await.starts_with("the data said"));
    assert_eq!(statements(&s).len(), 2);

    // Approved again but without a secret, the agent still has its tool, which says what is missing.
    let publish = format!("{BASE}/agents/{agent}/publish");
    let first = Some(json!({"version": 1}));
    s.call("POST", &publish, Some(&ana), first).await;
    s.call("PUT", &access, Some(&ana), None).await;
    assert_eq!(set(&ana, "").await.status, StatusCode::NO_CONTENT);
    assert!(vault.secrets().is_empty());
    assert!(run(&s, &workflow).await.contains("no service principal"));
    assert_eq!(statements(&s).len(), 2);

    let trail = s
        .call("GET", &format!("{BASE}/audit?limit=500"), Some(&ana), None)
        .await;
    assert!(!trail.body.contains(PRINCIPAL));
    for action in [
        "connection.secret.set",
        "workflow.tools.approve",
        "workflow.tools.withdraw",
        "connection.secret.remove",
    ] {
        assert!(trail.body.contains(action), "{action} is not in the trail");
    }
}
