//! The client against a server that speaks `OpenAI`'s streaming format (a test server: the real service is tried by the ignored test).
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

use std::fmt::Write as _;

use axum::{Router, http::StatusCode, response::IntoResponse, routing::post};
use futures_util::StreamExt;
use loamz_agents_kernel::{
    Attachment, Message, Model, ModelEvent, ModelRequest, Role, ToolCall, ToolSpec, Usage,
};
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
        conversation: "c1".into(),
        messages: vec![Message::new(Role::User, "hi")],
        tools: vec![],
        max_output_tokens: 64,
    }
}

#[tokio::test]
async fn an_answer_cut_off_before_it_says_anything_or_held_back_is_a_failure() {
    for (reason, said) in [
        ("max_output_tokens", "length limit"),
        ("content_filter", "held the answer back"),
    ] {
        let sse = format!(
            "data: {{\"type\":\"response.incomplete\",\"response\":{{\"incomplete_details\":{{\"reason\":\"{reason}\"}}}}}}\n\n"
        );
        let base = serve(Router::new().route(
            "/v1/responses",
            post(move || async move { ([("content-type", "text/event-stream")], sse) }),
        ))
        .await;
        let model = OpenAi::new(&base, "k".into(), "test-model");
        let events: Vec<_> = model.stream(ask()).collect().await;
        assert!(
            matches!(&events[..], [Err(e)] if e.to_string().contains(said)),
            "{events:?}"
        );
    }
}

#[tokio::test]
async fn text_arrives_in_pieces_and_the_usage_closes_it() {
    let sse = concat!(
        "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{}}\n\n",
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hel\"}\n\n",
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"lo\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}}\n\n",
    );
    let base = serve(Router::new().route(
        "/v1/responses",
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
                output_tokens: 2,
                cached_tokens: 0,
            }),
        ]
    );
}

#[tokio::test]
async fn a_tool_call_is_given_and_the_request_carries_the_tools_and_what_is_attached() {
    let sse = concat!(
        "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"reasoning\"}}\n\n",
        "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"add\",\"arguments\":\"{\\\"a\\\":2,\\\"b\\\":3}\"}}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":9,\"output_tokens\":4}}}\n\n",
    );
    let seen = std::sync::Arc::new(std::sync::Mutex::new(None));
    let record = seen.clone();
    let base = serve(Router::new().route(
        "/v1/responses",
        post(move |axum::Json(body): axum::Json<serde_json::Value>| {
            let record = record.clone();
            async move {
                *record.lock().expect("lock") = Some(body);
                ([("content-type", "text/event-stream")], sse)
            }
        }),
    ))
    .await;
    let model = OpenAi::new(&base, "k".into(), "m");
    let mut request = ask();
    request.messages[0].attachments = vec![attachment("cat.png", "image/png")];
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
    let mut answer = Message::tool("call_0", "2");
    answer.attachments = vec![attachment("a.pdf", "application/pdf")];
    request.messages.push(answer);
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
                output_tokens: 4,
                cached_tokens: 0,
            }),
        ]
    );
    let body = seen.lock().expect("lock").clone().expect("a request");
    assert_eq!(body["store"], false);
    assert_eq!(body["prompt_cache_key"], "c1");
    assert_eq!(body["tools"][0]["name"], "add");
    assert_eq!(
        body["input"],
        serde_json::json!([
            {"role": "user", "content": [
                {"type": "input_text", "text": "hi"},
                {"type": "input_image", "image_url": "data:image/png;base64,AQID"},
            ]},
            {"type": "function_call", "call_id": "call_0", "name": "add", "arguments": "{\"a\":1,\"b\":1}"},
            {"type": "function_call_output", "call_id": "call_0", "output": [
                {"type": "input_text", "text": "2"},
                {"type": "input_file", "filename": "a.pdf", "file_data": "data:application/pdf;base64,AQID"},
            ]},
        ])
    );
}

/// An answer with a sealed thought, a word on the way and a call, as the service streams it.
fn thoughtful() -> (Vec<serde_json::Value>, String) {
    let items = vec![
        serde_json::json!({"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "sealed"}),
        serde_json::json!({"type": "message", "id": "msg_1", "role": "assistant", "phase": "commentary", "content": [{"type": "output_text", "text": "Let me see."}]}),
        serde_json::json!({"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "add", "arguments": "{}"}),
    ];
    let mut sse = String::new();
    for item in &items {
        let event = serde_json::json!({"type": "response.output_item.done", "item": item});
        let _ = write!(sse, "data: {event}\n\n");
    }
    sse.push_str("data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":2000,\"output_tokens\":4,\"input_tokens_details\":{\"cached_tokens\":1920}}}}\n\n");
    (items, sse)
}

#[tokio::test]
async fn an_answer_goes_back_as_it_was_to_the_model_that_gave_it_and_in_plain_words_where_it_is_not_taken()
 {
    let (items, sse) = thoughtful();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = seen.clone();
    let sealed_for_another = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let other_key = sealed_for_another.clone();
    let base = serve(Router::new().route(
        "/v1/responses",
        post(move |axum::Json(body): axum::Json<serde_json::Value>| {
            let refuse = other_key.load(std::sync::atomic::Ordering::Relaxed)
                && body["input"].to_string().contains("sealed");
            record.lock().expect("lock").push(body["input"].clone());
            let sse = sse.clone();
            async move {
                if refuse {
                    let body = "{\"error\":{\"message\":\"could not be verified\"}}";
                    return (StatusCode::BAD_REQUEST, body).into_response();
                }
                ([("content-type", "text/event-stream")], sse).into_response()
            }
        }),
    ))
    .await;
    let model = OpenAi::new(&base, "k".into(), "m");
    let answer = |model: &OpenAi, request: ModelRequest| {
        model
            .stream(request)
            .map(|e| e.expect("ok"))
            .collect::<Vec<_>>()
    };
    let events = answer(&model, ask()).await;
    let [
        ModelEvent::Call(call),
        ModelEvent::Original(original),
        ModelEvent::Done(usage),
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!((&original.items, usage.cached_tokens), (&items, 1920));
    assert!(!format!("{original:?}").contains("sealed"));

    let mut next = ask();
    let mut said = Message::assistant("Let me see.", vec![call.clone()]);
    said.original = Some(original.clone());
    next.messages.push(said);
    next.messages.push(Message::tool("call_1", "5"));
    let last = || seen.lock().expect("lock").last().cloned().expect("asked");
    answer(&model, next.clone()).await;
    assert_eq!(last().as_array().expect("items")[1..4], items[..]);
    // Another model, or the same one that does not take it back: what was said, without the thoughts.
    let plain = serde_json::json!([
        {"role": "assistant", "content": "Let me see."},
        {"type": "function_call", "call_id": "call_1", "name": "add", "arguments": "{}"},
    ]);
    let other = OpenAi::new(&base, "k".into(), "another");
    answer(&other, next.clone()).await;
    assert_eq!(
        last().as_array().expect("items")[1..3],
        plain.as_array().expect("items")[..]
    );
    sealed_for_another.store(true, std::sync::atomic::Ordering::Relaxed);
    answer(&model, next).await;
    assert_eq!(
        last().as_array().expect("items")[1..3],
        plain.as_array().expect("items")[..]
    );
    assert_eq!(seen.lock().expect("lock").len(), 5);
}

fn attachment(name: &str, media_type: &str) -> Attachment {
    Attachment {
        name: name.into(),
        media_type: media_type.into(),
        bytes: [1, 2, 3].into(),
    }
}

#[tokio::test]
async fn a_refused_key_is_reported_without_quoting_the_key() {
    let base = serve(Router::new().route(
        "/v1/responses",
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
        "/v1/responses",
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
        conversation: "c1".into(),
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
    let model = OpenAi::new("https://api.openai.com", key, "gpt-5.4-mini");
    let request = ModelRequest {
        conversation: "c1".into(),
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

#[tokio::test]
async fn texts_become_vectors_of_length_one_in_the_order_given() {
    use loamz_agents_knowledge::Embedder;
    let base = serve(Router::new().route(
        "/v1/embeddings",
        post(|| async {
            // The vendor may answer out of order; the index says which text each is for.
            axum::Json(serde_json::json!({"data": [{"index": 1, "embedding": [0.0, 3.0]}, {"index": 0, "embedding": [3.0, 4.0]}]}))
        }),
    ))
    .await;
    let embedder = loamz_agents_providers::OpenAiEmbedder::new(&base, "k".into(), "m");
    let v = embedder
        .embed(&["a".into(), "b".into()])
        .await
        .expect("vectors");
    assert_eq!(v[0], vec![0.6, 0.8]);
    assert_eq!(v[1], vec![0.0, 1.0]);
}

#[tokio::test]
async fn an_embedding_failure_does_not_quote_the_key() {
    use loamz_agents_knowledge::Embedder;
    let base = serve(Router::new().route(
        "/v1/embeddings",
        post(|| async {
            (
                StatusCode::UNAUTHORIZED,
                "{\"error\":{\"message\":\"Incorrect API key provided: sk-abc***xyz\"}}",
            )
                .into_response()
        }),
    ))
    .await;
    let err = loamz_agents_providers::OpenAiEmbedder::new(&base, "k".into(), "m")
        .embed(&["a".into()])
        .await
        .expect_err("refused");
    assert!(
        !err.0.contains("sk-") && err.0.contains("refused"),
        "{}",
        err.0
    );
}

/// The real service reads a picture a tool gave back. Run with `LOAMZ_TEST_OPENAI_KEY=… cargo test -p loamz-agents-providers -- --ignored`.
#[tokio::test]
#[ignore = "calls the real service with a key"]
async fn the_real_service_sees_what_a_tool_gave_back() {
    let key = std::env::var("LOAMZ_TEST_OPENAI_KEY").expect("LOAMZ_TEST_OPENAI_KEY");
    let model = OpenAi::new("https://api.openai.com", key, "gpt-5.4-mini");
    let show = |name: &str, media_type: &str, bytes: &[u8]| Attachment {
        name: name.into(),
        media_type: media_type.into(),
        bytes: bytes.into(),
    };
    let mut answer = Message::tool("call_0", "the page and the picture");
    answer.attachments = vec![
        show(
            "colour.png",
            "image/png",
            include_bytes!("../fixtures/red.png"),
        ),
        show(
            "word.pdf",
            "application/pdf",
            include_bytes!("../fixtures/word.pdf"),
        ),
    ];
    let request = ModelRequest {
        conversation: "c1".into(),
        messages: vec![
            Message::new(
                Role::User,
                "Call look. Then name the colour of the picture and the word written in the document.",
            ),
            Message::assistant(
                "",
                vec![ToolCall {
                    id: "call_0".into(),
                    name: "look".into(),
                    arguments: serde_json::json!({}),
                }],
            ),
            answer,
        ],
        tools: vec![ToolSpec {
            name: "look".into(),
            description: "Shows a picture and a document.".into(),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        }],
        max_output_tokens: 600,
    };
    let text: String = model
        .stream(request)
        .map(|e| e.expect("ok"))
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .filter_map(|e| match e {
            ModelEvent::Delta(t) => Some(t),
            _ => None,
        })
        .collect();
    let text = text.to_lowercase();
    assert!(text.contains("red") && text.contains("pelican"), "{text}");
}

#[tokio::test]
async fn a_letter_that_arrives_in_two_pieces_is_still_that_letter() {
    let sse = concat!(
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"नमस्ते 👋\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{}}\n\n",
    );
    let base = serve(Router::new().route(
        "/v1/responses",
        post(move || async move {
            let pieces = sse
                .bytes()
                .map(|b| Ok::<_, std::convert::Infallible>(vec![b]));
            axum::body::Body::from_stream(futures_util::stream::iter(pieces))
        }),
    ))
    .await;
    let model = OpenAi::new(&base, "k".into(), "m");
    let events: Vec<_> = model.stream(ask()).map(|e| e.expect("ok")).collect().await;
    assert_eq!(
        events,
        [
            ModelEvent::Delta("नमस्ते 👋".into()),
            ModelEvent::Done(Usage::default())
        ]
    );
}

#[tokio::test]
async fn a_busy_vendor_is_asked_once_more_and_a_clear_no_is_not() {
    for (status, body, asked, works) in [
        (429, "{}", 2, true),
        (503, "{}", 2, true),
        (
            429,
            r#"{"error":{"message":"pay first","code":"insufficient_quota"}}"#,
            1,
            false,
        ),
        (400, r#"{"error":{"message":"bad request"}}"#, 1, false),
    ] {
        let count = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = count.clone();
        let base = serve(Router::new().route(
            "/v1/responses",
            post(move || async move {
                if counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                    return "data: {\"type\":\"response.completed\",\"response\":{}}\n"
                        .into_response();
                }
                let status = StatusCode::from_u16(status).expect("status");
                (status, [("retry-after", "0")], body).into_response()
            }),
        ))
        .await;
        let events: Vec<_> = OpenAi::new(&base, "k".into(), "m")
            .stream(ask())
            .collect()
            .await;
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), asked);
        assert_eq!(matches!(events[..], [Ok(_)]), works, "{events:?}");
    }
}
