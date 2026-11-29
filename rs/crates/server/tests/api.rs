//! The API end to end through the router: who may do what, and that an answer streams and is kept.
#![allow(clippy::expect_used)]

mod common;

use std::sync::Arc;

use axum::http::StatusCode;
use common::{
    expired_token, server, token, token_for_another_audience, token_signed_by_another_key,
};
use serde_json::json;
use tokio::sync::Notify;

const W: &str = "/api/v1/workspaces/w1/threads";

#[tokio::test]
async fn a_call_without_a_valid_token_is_refused_as_a_problem() {
    let s = server(None).await;
    for token in [
        None,
        Some("garbage".to_owned()),
        Some(token_for_another_audience("ana")),
        Some(token_signed_by_another_key("ana")),
        Some(expired_token("ana")),
    ] {
        let r = s.call("GET", W, token.as_deref(), None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{token:?}");
        assert_eq!(r.content_type, "application/problem+json");
        assert_eq!(r.json()["status"], 401);
    }
}

#[tokio::test]
async fn a_person_sees_only_their_own_threads() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let made = s
        .call("POST", W, Some(&ana), Some(json!({"title": "plans"})))
        .await;
    assert_eq!(made.status, StatusCode::CREATED);
    let id = made.json()["id"].as_str().expect("id").to_owned();
    assert_eq!(
        s.call("GET", W, Some(&ana), None).await.json()["items"]
            .as_array()
            .expect("items")
            .len(),
        1
    );
    assert!(
        s.call("GET", W, Some(&bob), None).await.json()["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    for (method, path, body) in [
        ("GET", format!("{W}/{id}"), None),
        (
            "POST",
            format!("{W}/{id}/messages"),
            Some(json!({"text": "hi"})),
        ),
        ("POST", format!("{W}/{id}/stop"), None),
    ] {
        let r = s.call(method, &path, Some(&bob), body).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{method} {path}");
    }
    // The same thread id in another workspace is not found either.
    let other = format!("/api/v1/workspaces/w2/threads/{id}");
    assert_eq!(
        s.call("GET", &other, Some(&ana), None).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_message_streams_an_answer_and_the_thread_keeps_it() {
    let s = server(None).await;
    let ana = token("ana");
    let id = s.call("POST", W, Some(&ana), None).await.json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let r = s
        .call(
            "POST",
            &format!("{W}/{id}/messages"),
            Some(&ana),
            Some(json!({"text": "hello there"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(
        r.content_type.starts_with("text/event-stream"),
        "{}",
        r.content_type
    );
    let names: Vec<_> = r.events().into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names,
        [
            "run.started",
            "message.delta",
            "message.delta",
            "run.completed"
        ]
    );
    let done = r.events().pop().expect("last").1;
    assert_eq!(done["text"], "you gave 1 messages");
    assert_eq!(done["output_tokens"], 3);
    let thread = s
        .call("GET", &format!("{W}/{id}"), Some(&ana), None)
        .await
        .json();
    assert_eq!(thread["title"], "hello there");
    let said: Vec<_> = thread["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|m| {
            (
                m["role"].as_str().expect("r").to_owned(),
                m["text"].as_str().expect("t").to_owned(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            ("user".into(), "hello there".into()),
            ("assistant".to_owned(), "you gave 1 messages".to_owned())
        ]
    );
    // The next message is answered with the whole conversation.
    let again = s
        .call(
            "POST",
            &format!("{W}/{id}/messages"),
            Some(&ana),
            Some(json!({"text": "and?"})),
        )
        .await;
    assert_eq!(
        again.events().pop().expect("last").1["text"],
        "you gave 3 messages"
    );
}

#[tokio::test]
async fn a_bad_message_is_refused_before_anything_is_recorded() {
    let s = server(None).await;
    let ana = token("ana");
    let id = s.call("POST", W, Some(&ana), None).await.json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    for body in [json!({"text": "   "}), json!({"nope": 1}), json!("text")] {
        let r = s
            .call(
                "POST",
                &format!("{W}/{id}/messages"),
                Some(&ana),
                Some(body),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST);
    }
    assert!(
        s.call("GET", &format!("{W}/{id}"), Some(&ana), None)
            .await
            .json()["messages"]
            .as_array()
            .expect("m")
            .is_empty()
    );
}

#[tokio::test]
async fn a_thread_answers_one_message_at_a_time_and_a_run_can_be_stopped() {
    let gate = Arc::new(Notify::new());
    let s = Arc::new(server(Some(gate)).await);
    let ana = token("ana");
    let id = s.call("POST", W, Some(&ana), None).await.json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let first = {
        let (s, ana, id) = (s.clone(), ana.clone(), id.clone());
        tokio::spawn(async move {
            s.call(
                "POST",
                &format!("{W}/{id}/messages"),
                Some(&ana),
                Some(json!({"text": "slow"})),
            )
            .await
        })
    };
    // Wait until the run is going, then a second message is refused.
    let mut refused = None;
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let r = s
            .call(
                "POST",
                &format!("{W}/{id}/messages"),
                Some(&ana),
                Some(json!({"text": "second"})),
            )
            .await;
        if r.status == StatusCode::CONFLICT {
            refused = Some(r);
            break;
        }
    }
    assert_eq!(refused.expect("a conflict").json()["status"], 409);
    assert_eq!(
        s.call("POST", &format!("{W}/{id}/stop"), Some(&ana), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let stream = first.await.expect("joined");
    let last = stream.events().pop().expect("an event");
    assert_eq!(last.0, "run.failed");
    assert_eq!(last.1["reason"], "stopped");
    // Nothing is being answered now.
    assert_eq!(
        s.call("POST", &format!("{W}/{id}/stop"), Some(&ana), None)
            .await
            .status,
        StatusCode::CONFLICT
    );
}
