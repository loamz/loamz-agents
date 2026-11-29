//! The adapter against a server that speaks `OpenAI`'s streaming format (a test server: the real service is tried by the ignored test).
#![allow(
    clippy::expect_used,
    clippy::type_complexity,
    clippy::unnecessary_wraps,
    clippy::must_use_candidate,
    clippy::doc_markdown,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::unnecessary_literal_bound
)]

use axum::{Router, http::StatusCode, response::IntoResponse, routing::post};
use futures_util::StreamExt;
use loamz_agents_kernel::{
    Message, Model, ModelEvent, ModelRequest, Role, ToolCall, ToolSpec, Usage,
};
use loamz_agents_providers::{GenAi, genai_adapter::Vendor};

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
        tools: vec![],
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
    let model = GenAi::new(
        "test-model",
        "k",
        Some(&format!("{base}/v1/")),
        Some(Vendor::OpenAiChat),
    )
    .expect("client");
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
async fn a_tool_call_arrives_in_pieces_and_is_given_whole_and_the_request_carries_the_tools() {
    let sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"add\",\"arguments\":\"\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":2,\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"b\\\":3}\"}}]}}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":4}}\n\n",
        "data: [DONE]\n\n",
    );
    let seen = std::sync::Arc::new(std::sync::Mutex::new(None));
    let record = seen.clone();
    let base = serve(Router::new().route(
        "/v1/chat/completions",
        post(move |axum::Json(body): axum::Json<serde_json::Value>| {
            let record = record.clone();
            async move {
                *record.lock().expect("lock") = Some(body);
                ([("content-type", "text/event-stream")], sse)
            }
        }),
    ))
    .await;
    let model = GenAi::new(
        "m",
        "k",
        Some(&format!("{base}/v1/")),
        Some(Vendor::OpenAiChat),
    )
    .expect("client");
    let mut request = ask();
    request.tools = vec![ToolSpec {
        name: "add".into(),
        description: "Adds.".into(),
        parameters: serde_json::json!({"type": "object"}),
    }];
    request.messages.push(Message::assistant(
        "",
        vec![ToolCall {
            id: "call_0".into(),
            name: "add".into(),
            arguments: serde_json::json!({"a": 1, "b": 1}),
        }],
    ));
    request.messages.push(Message::tool("call_0", "2"));
    let events: Vec<_> = model
        .stream(request)
        .map(|e| e.expect("ok"))
        .collect()
        .await;
    assert_eq!(
        events,
        vec![
            ModelEvent::Call(ToolCall {
                id: "call_1".into(),
                name: "add".into(),
                arguments: serde_json::json!({"a": 2, "b": 3})
            }),
            ModelEvent::Done(Usage {
                input_tokens: 9,
                output_tokens: 4
            }),
        ]
    );
    let body = seen.lock().expect("lock").clone().expect("a request");
    assert_eq!(body["tools"][0]["function"]["name"], "add");
    assert_eq!(
        body["messages"][1]["tool_calls"][0]["function"]["arguments"],
        "{\"a\":1,\"b\":1}"
    );
    assert_eq!(
        body["messages"][2],
        serde_json::json!({"role": "tool", "tool_call_id": "call_0", "content": "2"})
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
    let model = GenAi::new(
        "m",
        "k",
        Some(&format!("{base}/v1/")),
        Some(Vendor::OpenAiChat),
    )
    .expect("client");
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
    let model = GenAi::new(
        "m",
        "k",
        Some(&format!("{base}/v1/")),
        Some(Vendor::OpenAiChat),
    )
    .expect("client");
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
    let model = GenAi::new("gpt-5.4-mini", &key, None, Some(Vendor::OpenAiChat)).expect("client");
    let request = ModelRequest {
        messages: vec![Message::new(
            Role::User,
            "Reply with the single word: ready",
        )],
        tools: vec![],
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
            _ => None,
        })
        .collect();
    assert!(text.to_lowercase().contains("ready"), "{text}");
    assert!(matches!(events.last(), Some(ModelEvent::Done(u)) if u.output_tokens > 0));
}

/// The real service asks for a tool when one fits. Run with `LOAMZ_TEST_OPENAI_KEY=… cargo test -p loamz-agents-providers -- --ignored`.
#[tokio::test]
#[ignore = "calls the real service with a key"]
async fn the_real_service_asks_for_a_tool() {
    let key = std::env::var("LOAMZ_TEST_OPENAI_KEY").expect("LOAMZ_TEST_OPENAI_KEY");
    let model = GenAi::new("gpt-5.4-mini", &key, None, Some(Vendor::OpenAiChat)).expect("client");
    let request = ModelRequest {
        messages: vec![Message::new(
            Role::User,
            "What is 1234 + 8765? Use the add tool.",
        )],
        tools: vec![ToolSpec {
            name: "add".into(),
            description: "Adds two integers.".into(),
            parameters: serde_json::json!({"type": "object", "properties": {"a": {"type": "integer"}, "b": {"type": "integer"}}, "required": ["a", "b"]}),
        }],
        max_output_tokens: 300,
    };
    let events: Vec<_> = model
        .stream(request)
        .map(|e| e.expect("ok"))
        .collect()
        .await;
    let call = events.iter().find_map(|e| match e {
        ModelEvent::Call(c) => Some(c.clone()),
        _ => None,
    });
    let call = call.expect("a tool call");
    assert_eq!(call.name, "add");
    assert_eq!(
        call.arguments["a"]
            .as_i64()
            .zip(call.arguments["b"].as_i64()),
        Some((1234, 8765))
    );
}
