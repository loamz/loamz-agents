//! What members are called, and inviting people by their email address.
#![allow(clippy::expect_used, clippy::similar_names)]

use crate::common;

use axum::http::StatusCode;
use common::{Server, server, token, token_saying};
use serde_json::{Value, json};

const BASE: &str = "/api/v1/workspaces/w1";

async fn members(s: &Server, who: &str) -> Vec<Value> {
    let answer = s
        .call("GET", &format!("{BASE}/members"), Some(who), None)
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    answer.json()["items"].as_array().cloned().expect("items")
}

async fn called(s: &Server, who: &str, subject: &str) -> (Value, Value) {
    let all = members(s, who).await;
    let found = all.iter().find(|m| m["subject"] == subject);
    let m = found.expect("a member");
    (m["name"].clone(), m["email"].clone())
}

async fn invited(s: &Server, who: &str) -> Value {
    s.call("GET", &format!("{BASE}/invitations"), Some(who), None)
        .await
        .json()["items"]
        .clone()
}

async fn invite(s: &Server, who: &str, email: &str, role: &str) -> StatusCode {
    let body = Some(json!({"email": email, "role": role}));
    s.call("POST", &format!("{BASE}/invitations"), Some(who), body)
        .await
        .status
}

async fn sign_in(s: &Server, token: &str) -> Value {
    s.call("GET", "/api/v1/me", Some(token), None).await.json()
}

fn dora(verified: &Value) -> String {
    let also =
        json!({"name": "Dora Diaz", "email": "Dora@Example.com", "email_verified": verified});
    token_saying("dora", &also)
}

#[tokio::test]
async fn members_have_the_name_and_verified_address_of_their_last_sign_in() {
    let s = server(None).await;
    let ana = token("ana");
    assert_eq!(called(&s, &ana, "bob").await, (json!(""), json!("")));

    let says = |name: &str, verified: bool| {
        let also = json!({"name": name, "email": "Bob@Example.com", "email_verified": verified});
        token_saying("bob", &also)
    };
    // An address anybody could have typed is not shown as theirs.
    assert_eq!(sign_in(&s, &says("Bob", false)).await["email"], json!(null));
    assert_eq!(called(&s, &ana, "bob").await, (json!("Bob"), json!("")));
    let me = sign_in(&s, &says("Bob Berg", true)).await;
    assert_eq!(me["email"], "bob@example.com");
    let now = (json!("Bob Berg"), json!("bob@example.com"));
    assert_eq!(called(&s, &ana, "bob").await, now);
}

#[tokio::test]
async fn an_invited_person_joins_when_they_sign_in_with_the_verified_address() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));

    // Only admins invite, and only to an address, in a role there is.
    assert_eq!(
        invite(&s, &bob, "dora@example.com", "member").await,
        StatusCode::NOT_FOUND
    );
    for (email, role) in [("dora", "member"), ("dora@example.com", "owner")] {
        assert_eq!(invite(&s, &ana, email, role).await, StatusCode::BAD_REQUEST);
    }
    for role in ["viewer", "member"] {
        let status = invite(&s, &ana, " Dora@example.com", role).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let waiting = invited(&s, &ana).await;
    assert_eq!(waiting.as_array().map(Vec::len), Some(1));
    assert_eq!(waiting[0]["email"], "dora@example.com");
    assert_eq!(waiting[0]["role"], "member");

    // Whoever only says they have the address is not let in.
    let sessions = format!("{BASE}/sessions");
    for unverified in [json!(false), json!(null), json!("false")] {
        let token = dora(&unverified);
        sign_in(&s, &token).await;
        let refused = s.call("GET", &sessions, Some(&token), None).await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND);
    }

    let verified = dora(&json!(true));
    sign_in(&s, &verified).await;
    let inside = s.call("GET", &sessions, Some(&verified), None).await;
    assert_eq!(inside.status, StatusCode::OK);
    assert_eq!(invited(&s, &ana).await, json!([]));
    let name = (json!("Dora Diaz"), json!("dora@example.com"));
    assert_eq!(called(&s, &ana, "dora").await, name);
    assert_eq!(
        invite(&s, &ana, "dora@example.com", "admin").await,
        StatusCode::CONFLICT
    );

    // The trail says what happened, and never the address, because it cannot be taken out of it.
    let trail = s
        .call("GET", &format!("{BASE}/audit?limit=500"), Some(&ana), None)
        .await;
    assert!(trail.body.contains("member.invite") && trail.body.contains("member.join"));
    assert!(!trail.body.contains("example.com"), "{}", trail.body);
}

#[tokio::test]
async fn an_invitation_taken_back_lets_nobody_in() {
    let s = server(None).await;
    let ana = token("ana");
    invite(&s, &ana, "dora@example.com", "member").await;
    let path = format!("{BASE}/invitations/dora@example.com");
    let withdraw = async || s.call("DELETE", &path, Some(&ana), None).await.status;
    assert_eq!(withdraw().await, StatusCode::NO_CONTENT);
    assert_eq!(withdraw().await, StatusCode::NOT_FOUND);
    sign_in(&s, &dora(&json!(true))).await;
    assert!(
        members(&s, &ana)
            .await
            .iter()
            .all(|m| m["subject"] != "dora")
    );
}

#[tokio::test]
async fn a_person_who_left_or_was_erased_is_forgotten() {
    let s = server(None).await;
    let ana = token("ana");
    let verified = dora(&json!(true));
    let member = format!("{BASE}/members/dora");
    let erasures = format!("{BASE}/erasures");
    for (method, path, body) in [
        ("DELETE", &member, None),
        ("POST", &erasures, Some(json!({"subject": "dora"}))),
    ] {
        invite(&s, &ana, "dora@example.com", "member").await;
        sign_in(&s, &verified).await;
        let gone = s.call(method, path, Some(&ana), body).await;
        assert!(gone.status.is_success(), "{}", gone.body);
        // Signing in again does not make the server remember someone who is in no workspace.
        sign_in(&s, &verified).await;
        let again = Some(json!({"role": "viewer"}));
        s.call("PUT", &member, Some(&ana), again).await;
        assert_eq!(called(&s, &ana, "dora").await, (json!(""), json!("")));
        s.call("DELETE", &member, Some(&ana), None).await;
    }
}
