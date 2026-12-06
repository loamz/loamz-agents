//! Data's events start the workflows that listen: read as the workspace's identity, each once, and nobody can fake one.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

use crate::common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::http::StatusCode;
use common::{Mode, server_with_mcp, token};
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

#[tokio::test]
async fn a_data_event_starts_the_listening_workflow_once_and_is_read_as_the_workspace_identity() {
    let unused = "127.0.0.1:1".parse().expect("address");
    let s = server_with_mcp(
        None,
        Mode::Count,
        Some((Endpoints::for_test(unused), Arc::new(Vault::default()))),
    )
    .await;
    let (ana, bob) = (token("ana"), token("bob"));
    // A workflow that listens: an approval, so its run stays where it can be looked at.
    let workflow = s
        .call(
            "POST",
            &format!("{BASE}/workflows"),
            Some(&ana),
            Some(json!({"name": "on-sales", "definition": {"steps": [
                {"id": "look", "kind": "approval", "message": "{{ input.subject.name }} changed"}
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
    let set = s
        .call(
            "PUT",
            &format!("{BASE}/workflows/{workflow}/triggers"),
            Some(&ana),
            Some(json!({"topics": ["data.table.committed"]})),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);

    // A person cannot say that Data said something.
    let faked = s
        .call(
            "POST",
            &format!("{BASE}/topics/data.table.committed/messages"),
            Some(&bob),
            Some(json!({"body": {}})),
        )
        .await;
    assert_eq!(faked.status, StatusCode::BAD_REQUEST, "{}", faked.body);

    // Without an identity nothing is read.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        s.seen
            .lock()
            .expect("seen")
            .iter()
            .all(|r| r.path != "/events")
    );

    let identity = s
        .call(
            "PUT",
            &format!("{BASE}/workflow-identity"),
            Some(&ana),
            Some(json!({"token": "lsp_w1"})),
        )
        .await;
    assert_eq!(identity.status, StatusCode::OK, "{}", identity.body);

    // The owner sees the run the event started.
    let runs = async || -> Vec<Value> {
        s.call("GET", &format!("{BASE}/workflow-runs"), Some(&ana), None)
            .await
            .json()["items"]
            .as_array()
            .expect("items")
            .clone()
    };
    let mut found = vec![];
    for _ in 0..200 {
        found = runs().await;
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(found.len(), 1, "{found:?}");
    // Looking again, many times, starts nothing more.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(runs().await.len(), 1);

    let events: Vec<_> = s
        .seen
        .lock()
        .expect("seen")
        .iter()
        .filter(|r| r.path == "/events")
        .map(|r| (r.authorization.clone(), r.catalogs.clone()))
        .collect();
    assert!(events.len() >= 2);
    // As the identity, and not narrowed to no catalog (which would hide every table).
    assert!(
        events
            .iter()
            .all(|e| *e == ("Bearer lsp_w1".to_owned(), None))
    );
}
