//! What happens in Loamz Data starts the workflows that listen: read with the connection's secret, each once, and nobody can fake one.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

use crate::common;

use std::{sync::Arc, time::Duration};

use axum::http::StatusCode;
use common::{DATA_CONNECTION, EVENTUAL_TIMEOUT, Mode, eventually, server_with_vault, token};
use serde_json::{Value, json};

use crate::fake_data::PRINCIPAL;

const BASE: &str = "/api/v1/workspaces/w1";

#[tokio::test]
async fn an_event_of_a_connection_starts_the_listening_workflow_once_and_is_read_with_its_secret() {
    let s = server_with_vault(Mode::Count, &Arc::default()).await;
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
            "POST",
            &format!("{BASE}/triggers"),
            Some(&ana),
            Some(json!({"workflow_id": workflow, "topic": "data.table.committed"})),
        )
        .await;
    assert_eq!(set.status, StatusCode::CREATED, "{}", set.body);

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

    // Without a secret nothing is read: there is nobody to read as.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        s.seen
            .lock()
            .expect("seen")
            .iter()
            .all(|r| r.path != "/events")
    );

    let secret = s
        .call(
            "PATCH",
            &format!("{BASE}/connections/{DATA_CONNECTION}"),
            Some(&ana),
            Some(json!({"secret": PRINCIPAL})),
        )
        .await;
    assert_eq!(secret.status, StatusCode::NO_CONTENT, "{}", secret.body);

    // The owner sees the run the event started.
    let runs = async || -> Vec<Value> {
        s.call("GET", &format!("{BASE}/workflow-runs"), Some(&ana), None)
            .await
            .json()["items"]
            .as_array()
            .expect("items")
            .clone()
    };
    let found = eventually(EVENTUAL_TIMEOUT, || async {
        let found = runs().await;
        (!found.is_empty()).then_some(found)
    })
    .await;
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
    // As the service principal, and not narrowed to no catalog (which would hide every table).
    assert!(
        events
            .iter()
            .all(|e| *e == (format!("Bearer {PRINCIPAL}"), None))
    );
}
