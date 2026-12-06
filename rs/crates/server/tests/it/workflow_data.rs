//! Workflows that read data: only with a workspace identity an admin set, only in a version an admin approved, with the agents as
//! they were then, and never as the person.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

use crate::common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::http::StatusCode;
use common::{Mode, Server, server_with_mcp, token};
use loamz_agents_mcp::Endpoints;
use loamz_agents_server::{
    error::{Error, Result},
    mcp::SecretStore,
};
use serde_json::{Value, json};

const BASE: &str = "/api/v1/workspaces/w1";

#[derive(Default)]
struct Vault(Mutex<HashMap<String, String>>);

#[async_trait::async_trait]
impl SecretStore for Vault {
    async fn write(&self, reference: &str, credential: &str) -> Result<()> {
        self.0
            .lock()
            .expect("vault")
            .insert(reference.to_owned(), credential.to_owned());
        Ok(())
    }

    async fn get(&self, reference: &str) -> Result<String> {
        self.0
            .lock()
            .expect("vault")
            .get(reference)
            .cloned()
            .ok_or(Error::NotFound)
    }

    async fn destroy(&self, reference: &str) -> Result<()> {
        self.0.lock().expect("vault").remove(reference);
        Ok(())
    }
}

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
    for _ in 0..200 {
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
            return v["steps"][0]["output"].as_str().expect("output").to_owned();
        }
        assert_ne!(v["state"], "failed", "{v}");
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the run did not finish");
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
async fn a_workflow_reads_data_only_as_an_approved_version_with_the_workspace_identity() {
    let vault = Arc::new(Vault::default());
    let unused = "127.0.0.1:1".parse().expect("address");
    let s = server_with_mcp(
        None,
        Mode::QueriesThenSays,
        Some((Endpoints::for_test(unused), vault.clone())),
    )
    .await;
    let (ana, bob) = (token("ana"), token("bob"));
    let agent = s
        .call(
            "POST",
            &format!("{BASE}/agents"),
            Some(&ana),
            Some(json!({"name": "reader", "instructions": "You read.", "tools": ["query"], "catalogs": ["c1"]})),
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
    let identity = format!("{BASE}/workflow-identity");
    let access = format!("{BASE}/workflows/{workflow}/versions/1/data-access");

    // No identity, no approval: the step answers without tools.
    assert!(!run(&s, &workflow).await.starts_with("the data said"));

    // Only an admin sets the identity, and only a token Data accepts for this workspace.
    let set = async |who: &str, secret: &str| {
        s.call("PUT", &identity, Some(who), Some(json!({"token": secret})))
            .await
    };
    assert_eq!(set(&bob, "lsp_w1").await.status, StatusCode::NOT_FOUND);
    for bad in ["not-a-principal", "lsp_someone_else"] {
        assert_eq!(
            set(&ana, bad).await.status,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    assert!(vault.0.lock().expect("vault").is_empty());
    let made = set(&ana, "lsp_w1").await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert!(!made.body.contains("lsp_w1"));
    let shown = s.call("GET", &identity, Some(&bob), None).await;
    assert_eq!(shown.json(), json!({"configured": true}));

    // The identity alone reads nothing: the version is not approved.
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
    assert_eq!(before["agents"][0]["catalogs"], json!(["c1"]));
    let approved = s.call("PUT", &access, Some(&ana), None).await;
    assert_eq!(approved.status, StatusCode::OK, "{}", approved.body);
    assert_eq!(approved.json()["approved"], true);

    // Approved: it reads as the workspace's identity, never as the person who started it, within the agent's catalogs.
    assert!(run(&s, &workflow).await.starts_with("the data said"));
    assert_eq!(
        statements(&s),
        [("Bearer lsp_w1".to_owned(), Some("c1".to_owned()))]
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

    assert_eq!(
        s.call("DELETE", &identity, Some(&ana), None).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(vault.0.lock().expect("vault").is_empty());

    let trail = s
        .call("GET", &format!("{BASE}/audit?limit=500"), Some(&ana), None)
        .await;
    assert!(!trail.body.contains("lsp_w1"));
    for action in [
        "identity.set",
        "workflow.data.approve",
        "workflow.data.revoke",
        "identity.clear",
    ] {
        assert!(trail.body.contains(action), "{action} is not in the trail");
    }
}
