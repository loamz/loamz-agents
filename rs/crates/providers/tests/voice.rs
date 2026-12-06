//! The speech client against a server that speaks `OpenAI`'s audio formats (a test server: the real service is not called here).
#![allow(clippy::expect_used, clippy::doc_markdown)]

use axum::{
    Json, Router,
    body::Bytes,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use futures_util::StreamExt;
use loamz_agents_kernel::{Hints, Say, Voice, VoiceError};
use loamz_agents_providers::{OpenAiVoice, VoiceModels};
use serde_json::{Value, json};

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
    format!("http://{addr}")
}

fn voice(base: &str) -> OpenAiVoice {
    OpenAiVoice::new(base, "k".into(), VoiceModels::default())
}

#[tokio::test]
async fn a_recording_is_sent_with_the_key_and_the_text_comes_back() {
    let base = serve(Router::new().route(
        "/v1/audio/transcriptions",
        post(|h: HeaderMap, body: Bytes| async move {
            let text = String::from_utf8_lossy(&body);
            assert_eq!(h["authorization"], "Bearer k");
            assert!(text.contains("gpt-4o-mini-transcribe") && text.contains("talk.webm"));
            assert!(text.contains("name=\"language\"") && text.contains("RIFF"));
            Json(json!({"text": "hello there"}))
        }),
    ))
    .await;
    let hints = Hints {
        language: Some("en".into()),
        ..Hints::default()
    };
    assert_eq!(
        voice(&base)
            .transcribe(b"RIFFdata".to_vec(), "talk.webm", &hints)
            .await
            .expect("text"),
        "hello there"
    );
    let empty = voice(&base).transcribe(vec![], "a.webm", &hints).await;
    assert!(matches!(empty, Err(VoiceError::Invalid(_))));
}

#[tokio::test]
async fn speech_streams_back_and_a_refusal_is_told_before_any_audio() {
    let base = serve(Router::new().route(
        "/v1/audio/speech",
        post(|Json(body): Json<Value>| async move {
            if body["input"] == "bad" {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": {"message": "that voice does not exist"}})),
                )
                    .into_response();
            }
            assert_eq!(body["response_format"], "wav");
            assert_eq!(body["voice"], "coral");
            (StatusCode::OK, Json(json!("audio"))).into_response()
        }),
    ))
    .await;
    let v = voice(&base);
    let said = v
        .speak(&Say {
            text: "hi".into(),
            format: Some("wav".into()),
            ..Say::default()
        })
        .await
        .expect("speech");
    assert_eq!(said.content_type, "audio/wav");
    let bytes: Vec<u8> = said
        .chunks
        .map(|c| c.expect("chunk"))
        .collect::<Vec<_>>()
        .await
        .concat();
    assert_eq!(bytes, b"\"audio\"");

    let refused = v
        .speak(&Say {
            text: "bad".into(),
            ..Say::default()
        })
        .await;
    assert!(matches!(refused, Err(VoiceError::Invalid(ref m)) if m == "that voice does not exist"));
    let unknown = v
        .speak(&Say {
            text: "hi".into(),
            format: Some("ogg".into()),
            ..Say::default()
        })
        .await;
    assert!(matches!(unknown, Err(VoiceError::Invalid(_))));
}

#[tokio::test]
async fn a_live_voice_key_names_the_model_and_a_bad_key_is_the_providers_refusal() {
    let base = serve(Router::new().route(
        "/v1/realtime/client_secrets",
        post(|Json(body): Json<Value>| async move {
            assert_eq!(body["session"]["model"], "gpt-realtime");
            Json(json!({"value": "ek_1", "expires_at": 1_900_000_000}))
        }),
    ))
    .await;
    let made = voice(&base).realtime(None, None).await.expect("session");
    assert_eq!(
        (
            made.client_secret.as_str(),
            made.expires_at,
            made.model.as_str()
        ),
        ("ek_1", 1_900_000_000, "gpt-realtime")
    );
    let denied = serve(Router::new().route(
        "/v1/realtime/client_secrets",
        post(|| async { StatusCode::UNAUTHORIZED }),
    ))
    .await;
    assert!(matches!(
        voice(&denied).realtime(None, None).await,
        Err(VoiceError::Unavailable(ref m)) if m.contains("refused the key")
    ));
}

#[tokio::test]
async fn transcription_and_speech_can_go_to_a_local_server_while_live_keys_stay_with_the_first() {
    let local = serve(
        Router::new()
            .route(
                "/v1/audio/transcriptions",
                post(|h: HeaderMap| async move {
                    assert_eq!(h["authorization"], "Bearer local");
                    Json(json!({"text": "from the local server"}))
                }),
            )
            .route(
                "/v1/audio/speech",
                post(|h: HeaderMap| async move {
                    assert_eq!(h["authorization"], "Bearer local");
                    (StatusCode::OK, Bytes::from_static(b"RIFFwav"))
                }),
            ),
    )
    .await;
    let remote = serve(Router::new().route(
        "/v1/realtime/client_secrets",
        post(|h: HeaderMap| async move {
            assert_eq!(h["authorization"], "Bearer remote");
            Json(json!({"value": "ek_1", "expires_at": 1}))
        }),
    ))
    .await;
    let voice = OpenAiVoice::new(&remote, "remote".into(), VoiceModels::default())
        .speech_at(&local, "local".into());
    let hints = Hints::default();
    assert_eq!(
        voice
            .transcribe(b"RIFFdata".to_vec(), "a.webm", &hints)
            .await
            .expect("text"),
        "from the local server"
    );
    let say = Say {
        text: "hello".into(),
        ..Say::default()
    };
    assert!(voice.speak(&say).await.is_ok());
    assert!(voice.realtime(None, None).await.is_ok());
}
