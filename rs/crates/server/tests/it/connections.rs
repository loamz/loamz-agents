//! A workspace's connections: who may add, change and remove one, and that each system is reached in one way only.
#![allow(clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use std::sync::Arc;

use axum::http::StatusCode;
use common::{DATA_CONNECTION, Mode, Vault, server, server_with_vault, token};
use serde_json::{Value, json};

use crate::fake_data::PRINCIPAL;

const W1: &str = "/api/v1/workspaces/w1/connections";
const W2: &str = "/api/v1/workspaces/w2/connections";

#[tokio::test]
async fn a_workspace_is_connected_to_loamz_data_once_by_an_admin_who_belongs_there_too() {
    let vault = Arc::new(Vault::default());
    let s = server_with_vault(Mode::Count, &vault).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let data = |address: &str| json!({"kind": "loamz-data", "address": address});

    // The kinds say how to ask for a connection.
    let kinds = s.call("GET", "/api/v1/connection-kinds", Some(&bob), None);
    let kinds = kinds.await.json();
    let names: Vec<_> = kinds["items"].as_array().expect("kinds").iter().collect();
    assert_eq!(
        (&names[0]["kind"], &names[0]["one_per_workspace"]),
        (&json!("loamz-data"), &json!(true))
    );
    assert_eq!(names[1]["kind"], "mcp");

    // It is there already, and only who may change it sees where it leads.
    let of = async |who: &str| {
        let list = s.call("GET", W1, Some(who), None).await.json();
        list["items"][0].clone()
    };
    let (for_ana, for_bob) = (of(&ana).await, of(&bob).await);
    assert_eq!(for_ana["address"], "w1");
    assert_eq!(for_ana["may_change"], true);
    assert_eq!(for_bob["address"], Value::Null);
    assert_eq!(for_bob["may_change"], false);
    let twice = s.call("POST", W1, Some(&ana), Some(data("w1"))).await;
    assert_eq!(twice.status, StatusCode::CONFLICT, "{}", twice.body);

    // A member does not connect a workspace, and cannot take the connection away.
    let refused = s.call("POST", W2, Some(&bob), Some(data("w2"))).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    assert!(refused.body.contains("only an admin"), "{}", refused.body);
    let one = format!("{W1}/{DATA_CONNECTION}");
    let taken = s.call("DELETE", &one, Some(&bob), None).await;
    assert_eq!(taken.status, StatusCode::NOT_FOUND);

    // An admin does, but not to a workspace of Data they are not in, and then also again.
    let gone = s.call("DELETE", &one, Some(&ana), None).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.body);
    for address in ["w9", "../w1", ""] {
        let refused = s.call("POST", W1, Some(&ana), Some(data(address))).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{address}");
    }
    let mut with_secret = data("w1");
    with_secret["secret"] = json!(PRINCIPAL);
    let again = s.call("POST", W1, Some(&ana), Some(with_secret)).await;
    assert_eq!(again.status, StatusCode::CREATED, "{}", again.body);
    assert_eq!(again.json()["has_secret"], true);
    assert!(!again.body.contains(PRINCIPAL));
    assert_eq!(vault.secrets(), [PRINCIPAL]);
    let one = format!("{W1}/{}", again.json()["id"].as_str().expect("id"));
    let test = format!("{one}/test");
    let works = s.call("POST", &test, Some(&ana), None).await;
    assert_eq!(works.status, StatusCode::NO_CONTENT, "{}", works.body);

    // Another secret takes the place of the old one, which is destroyed.
    let same = Some(json!({"secret": PRINCIPAL}));
    let changed = s.call("PATCH", &one, Some(&ana), same).await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT, "{}", changed.body);
    assert_eq!(vault.secrets().len(), 1);
    let empty = s.call("PATCH", &one, Some(&ana), Some(json!({}))).await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    s.call("DELETE", &one, Some(&ana), None).await;
    assert!(vault.secrets().is_empty());
}

#[tokio::test]
async fn loamz_data_is_not_reached_by_a_second_way() {
    let s = server(None).await;
    let data = s.data_address.clone();
    let as_mcp = json!({"kind": "mcp", "name": "warehouse", "address": format!("{data}/mcp")});
    let refused = s.call("POST", W1, Some(&token("ana")), Some(as_mcp)).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(refused.body.contains("Loamz Data"), "{}", refused.body);

    for body in [
        json!({"kind": "mcp", "name": "loamz-data", "address": "https://mcp.example.com"}),
        json!({"kind": "mcp", "name": "with.dot", "address": "https://mcp.example.com"}),
        json!({"kind": "mcp", "address": "https://mcp.example.com"}),
        json!({"kind": "fax", "name": "fax", "address": "1"}),
    ] {
        let refused = s.call("POST", W1, Some(&token("ana")), Some(body)).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    }
}

#[tokio::test]
async fn the_parts_of_a_connection_are_those_that_the_person_sees_there() {
    let s = server(None).await;
    let parts = format!("{W1}/{DATA_CONNECTION}/parts");
    let reply = s.call("GET", &parts, Some(&token("ana")), None).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.json()["items"], json!([{"id": "c1", "name": "shop"}]));

    // The person's exchanged token, and no narrowing: an empty narrowing would mean no catalog at all.
    {
        let seen = s.seen.lock().expect("lock");
        let asked = seen.iter().find(|call| call.path == "/securables");
        let asked = asked.expect("asked Data");
        assert!(asked.authorization.starts_with("Bearer dt:"), "{asked:?}");
        assert_eq!(asked.catalogs, None);
    }
    let forms = s.exchanges.lock().expect("lock").clone();
    assert_eq!(
        forms[0]["grant_type"],
        "urn:ietf:params:oauth:grant-type:token-exchange"
    );
    assert_eq!(forms[0]["audience"], "loamz-data");
    assert_eq!(forms[0]["client_id"], "loamz-agents");

    let elsewhere = format!("{W2}/{DATA_CONNECTION}/parts");
    let hidden = s.call("GET", &elsewhere, Some(&token("bob")), None).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_workspace_that_is_connected_to_one_of_data_is_found_by_its_members() {
    let s = server(None).await;
    let connected = async |who: &str, address: &str| {
        let path =
            format!("/api/v1/workspaces?connected_kind=loamz-data&connected_address={address}");
        let found = s.call("GET", &path, Some(&token(who)), None).await.json();
        let items = found["items"].as_array().expect("items").clone();
        items.iter().map(|w| w["id"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(connected("bob", "w1").await, [json!("w1")]);
    assert!(connected("bob", "w2").await.is_empty());
    assert!(connected("dave", "w1").await.is_empty());
}
