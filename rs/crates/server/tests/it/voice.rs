//! Speech: a recording to text, text to audio, and a key for a live voice session. A stand-in speech provider answers what it was given.
#![allow(clippy::expect_used)]

use crate::common;

use axum::http::StatusCode;
use common::{server, token};
use serde_json::json;

const A: &str = "/api/v1/workspaces/w1/audio";

#[tokio::test]
async fn a_recording_becomes_text_and_text_becomes_audio() {
    let s = server(None).await;
    let bob = token("bob");
    let said = s
        .call_bytes(
            "POST",
            &format!("{A}/transcriptions?filename=talk.webm&language=en"),
            Some(&bob),
            b"\x1a\x45\xdf\xa3",
        )
        .await;
    assert_eq!(said.status, StatusCode::OK);
    assert_eq!(said.json()["text"], "4 bytes of talk.webm in en");
    let empty = s
        .call_bytes("POST", &format!("{A}/transcriptions"), Some(&bob), b"")
        .await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        s.call_bytes("POST", &format!("{A}/transcriptions"), None, b"x")
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    let spoken = s
        .call(
            "POST",
            &format!("{A}/speech"),
            Some(&bob),
            Some(json!({"text": "hello"})),
        )
        .await;
    assert_eq!(spoken.status, StatusCode::OK);
    assert_eq!(spoken.content_type, "audio/mpeg");
    assert_eq!(spoken.body, "hello (spoken)");
    let refused = s
        .call(
            "POST",
            &format!("{A}/speech"),
            Some(&bob),
            Some(json!({"text": "refuse"})),
        )
        .await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    let long = s
        .call(
            "POST",
            &format!("{A}/speech"),
            Some(&bob),
            Some(json!({"text": "x".repeat(5000)})),
        )
        .await;
    assert_eq!(long.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_live_voice_key_is_made_for_a_member_only() {
    let s = server(None).await;
    let made = s
        .call(
            "POST",
            &format!("{A}/realtime-sessions"),
            Some(&token("bob")),
            Some(json!({"model": "m1"})),
        )
        .await;
    assert_eq!(made.status, StatusCode::OK);
    assert_eq!(made.json()["model"], "m1");
    assert_eq!(made.json()["client_secret"], "ek_test");
    let stranger = s
        .call(
            "POST",
            "/api/v1/workspaces/other/audio/realtime-sessions",
            Some(&token("bob")),
            None,
        )
        .await;
    assert_eq!(stranger.status, StatusCode::NOT_FOUND);
}
