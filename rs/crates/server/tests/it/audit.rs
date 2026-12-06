//! The audit trail over the API: only an admin reads it, it pages, and it says the chain is whole.
#![allow(clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use axum::http::StatusCode;
use common::{server, token};
use serde_json::json;

const A: &str = "/api/v1/workspaces/w1/agents";
const AUDIT: &str = "/api/v1/workspaces/w1/audit";

#[tokio::test]
async fn an_admin_reads_who_changed_what_and_the_chain_is_whole() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    for name in ["one", "two", "three"] {
        let made = s
            .call(
                "POST",
                A,
                Some(&bob),
                Some(json!({"name": name, "instructions": "x"})),
            )
            .await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    }
    // A member of the workspace is told what anyone is told about a thing they may not see.
    assert_eq!(
        s.call("GET", AUDIT, Some(&bob), None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("GET", &format!("{AUDIT}/verify"), Some(&bob), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("GET", AUDIT, None, None).await.status,
        StatusCode::UNAUTHORIZED
    );

    let all = s.call("GET", AUDIT, Some(&ana), None).await;
    assert_eq!(all.status, StatusCode::OK, "{}", all.body);
    let items = all.json()["items"].as_array().expect("items").clone();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["action"], "agent.create");
    assert_eq!(items[0]["actor"], "bob");
    assert_eq!(items[0]["seq"], 1);
    assert!(all.json()["next"].is_null());

    // Pages: a full page says where the next one starts, the last one does not.
    let first = s
        .call("GET", &format!("{AUDIT}?limit=2"), Some(&ana), None)
        .await;
    assert_eq!(first.json()["items"].as_array().expect("items").len(), 2);
    assert_eq!(first.json()["next"], 2);
    let rest = s
        .call("GET", &format!("{AUDIT}?after=2&limit=2"), Some(&ana), None)
        .await;
    assert_eq!(rest.json()["items"].as_array().expect("items").len(), 1);
    assert!(rest.json()["next"].is_null());
    for bad in ["limit=0", "limit=501", "after=-1"] {
        assert_eq!(
            s.call("GET", &format!("{AUDIT}?{bad}"), Some(&ana), None)
                .await
                .status,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }

    let checked = s
        .call("GET", &format!("{AUDIT}/verify"), Some(&ana), None)
        .await;
    assert_eq!(checked.json(), json!({"intact": true, "broken_at": null}));
}
