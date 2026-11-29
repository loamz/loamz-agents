//! The client against a server that speaks `OpenAI`'s streaming format (a test server: the real service is tried by the ignored test).
#![allow(clippy::expect_used)]

use axum::{Router, http::StatusCode, response::IntoResponse, routing::post};
use futures_util::StreamExt;
use loamz_agents_kernel::{Message, Model, ModelEvent, ModelRequest, Role, Usage};
use loamz_agents_providers::OpenAi;

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
    format!("http://{addr}")
}

fn ask() -> ModelRequest {
    ModelRequest {
        messages: vec![Message::new(Role::User, "hi")],
        max_output_tokens: 64,
    }
}

#[tokio::test]
async fn text_arrives_in_pieces_and_the_usage_closes_it() {
    let sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n\n",
        "data: [DONE]\n\n",
    );
    let base = serve(Router::new().route(
        "/v1/chat/completions",
        post(move || async move { ([("content-type", "text/event-stream")], sse) }),
    ))
    .await;
    let model = OpenAi::new(&base, "k".into(), "test-model");
    let events: Vec<_> = model.stream(ask()).map(|e| e.expect("ok")).collect().await;
    assert_eq!(
        events,
        vec![
            ModelEvent::Delta("Hel".into()),
            ModelEvent::Delta("lo".into()),
            ModelEvent::Done(Usage {
                input_tokens: 5,
                output_tokens: 2
            }),
        ]
    );
}

#[tokio::test]
async fn a_refused_key_is_reported_without_quoting_the_key() {
    let base = serve(Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            (
                StatusCode::UNAUTHORIZED,
                "{\"error\":{\"message\":\"Incorrect API key provided: sk-abc***xyz\"}}",
            )
                .into_response()
        }),
    ))
    .await;
    let model = OpenAi::new(&base, "k".into(), "m");
    let first = model.stream(ask()).next().await.expect("an item");
    let message = first.expect_err("an error").to_string();
    assert!(!message.contains("sk-"), "{message}");
    assert!(message.contains("refused"), "{message}");
}

#[tokio::test]
async fn a_vendor_error_is_passed_on_in_its_words() {
    let base = serve(Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                "{\"error\":{\"message\":\"Rate limit reached\"}}",
            )
                .into_response()
        }),
    ))
    .await;
    let model = OpenAi::new(&base, "k".into(), "m");
    let err = model
        .stream(ask())
        .next()
        .await
        .expect("an item")
        .expect_err("an error");
    assert_eq!(err.to_string(), "Rate limit reached");
}

/// The real service. Run with `LOAMZ_TEST_OPENAI_KEY=… cargo test -p loamz-agents-providers -- --ignored`.
#[tokio::test]
#[ignore = "calls the real service with a key"]
async fn the_real_service_answers() {
    let key = std::env::var("LOAMZ_TEST_OPENAI_KEY").expect("LOAMZ_TEST_OPENAI_KEY");
    let model = OpenAi::new("https://api.openai.com", key, "gpt-5.4-mini");
    let request = ModelRequest {
        messages: vec![Message::new(
            Role::User,
            "Reply with the single word: ready",
        )],
        max_output_tokens: 200,
    };
    let events: Vec<_> = model
        .stream(request)
        .map(|e| e.expect("ok"))
        .collect()
        .await;
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            ModelEvent::Delta(t) => Some(t.as_str()),
            ModelEvent::Done(_) => None,
        })
        .collect();
    assert!(text.to_lowercase().contains("ready"), "{text}");
    assert!(matches!(events.last(), Some(ModelEvent::Done(u)) if u.output_tokens > 0));
}
