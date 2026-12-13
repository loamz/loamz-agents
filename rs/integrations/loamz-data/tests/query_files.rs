//! The result of a query as a file for Python: fetched as the person within the agent's catalogs, and asked about again every time.
#![allow(clippy::expect_used)]

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse as _, Response},
    routing::{get, post},
};
use loamz_agents_integration::{
    ActingAs, ConnectionKind as _, GovernedFile, Link, OpenLink, Result, ResultFiles,
    TurnConnection,
};
use loamz_agents_kernel::ToolError;
use loamz_agents_loamz_data::{Data, Exchange, LoamzData};
use serde_json::{Value, json};
use tokio::sync::Mutex;

const RUN: &str = "0a5bb3f0-6f3d-4f0a-9a53-2f1f9f0f2a11";
const ARROW_STREAM: &str = "application/vnd.apache.arrow.stream";
/// The frame of an Arrow stream: the start of a message, then the end of the stream.
const STREAM: [u8; 16] = [
    0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0,
];

struct ToWorkspace;

#[async_trait]
impl Link for ToWorkspace {
    fn prefix(&self) -> &'static str {
        "loamz-data"
    }

    async fn open(&self) -> Result<OpenLink> {
        Ok(OpenLink {
            address: "w1".into(),
            secret: Some("lsp_reader".into()),
        })
    }
}

/// Keeps what is delivered, so that a test can ask for access again.
#[derive(Default)]
struct Delivered(Mutex<Vec<Box<dyn GovernedFile>>>);

#[async_trait]
impl ResultFiles for Delivered {
    async fn charge(&self, _: usize) -> std::result::Result<(), ToolError> {
        Ok(())
    }

    async fn deliver(&self, file: Box<dyn GovernedFile>) -> std::result::Result<String, ToolError> {
        assert_eq!(file.content().await?.len(), file.size());
        self.0.lock().await.push(file);
        Ok("/workspace/result.arrow".into())
    }
}

/// A Data server with one finished run, which can be taken back, and whose result is `content`.
async fn data_with(content: &'static [u8], revoked: Arc<AtomicBool>) -> LoamzData {
    fn check_reader(headers: &HeaderMap) {
        assert_eq!(headers["authorization"], "Bearer lsp_reader");
        assert_eq!(headers["x-loamz-catalogs"], "taxi");
    }
    let statements = |headers: HeaderMap, Json(body): Json<Value>| async move {
        check_reader(&headers);
        assert_eq!(body["export"], true);
        let export = json!({"bytes": STREAM.len(), "rows": 2});
        let columns = json!([{"name": "fare", "type": "Float64"}]);
        Json(
            json!({"id": RUN, "state": "succeeded", "result": {"columns": columns, "export": export}}),
        )
    };
    let run = move |headers: HeaderMap| async move {
        check_reader(&headers);
        let access = if revoked.load(Ordering::SeqCst) {
            "denied"
        } else {
            "available"
        };
        Json(json!({"state": "succeeded", "result_access": access}))
    };
    let result = move |headers: HeaderMap| async move {
        check_reader(&headers);
        assert_eq!(headers["accept"], ARROW_STREAM);
        let answer: Response = ([("content-type", ARROW_STREAM)], content).into_response();
        (StatusCode::OK, answer)
    };
    let workspace = "/api/v1/workspaces/w1";
    let router = Router::new()
        .route(&format!("{workspace}/sql/statements"), post(statements))
        .route(&format!("{workspace}/runs/{RUN}"), get(run))
        .route(&format!("{workspace}/runs/{RUN}/result"), get(result));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("a port");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move { axum::serve(listener, router).await });
    let nobody_signs_in = Exchange {
        endpoint: String::new(),
        client_id: String::new(),
        client_secret: String::new(),
    };
    let data = Data::new(&format!("http://{address}"), "", nobody_signs_in);
    LoamzData::new(data.expect("a client"))
}

async fn query(data: &LoamzData, files: &Arc<Delivered>) -> std::result::Result<Value, ToolError> {
    let connection = TurnConnection {
        link: Arc::new(ToWorkspace),
        acting: ActingAs::Service,
        parts: vec!["taxi".into()],
        result_files: Some(files.clone()),
    };
    let tools = data.tools(&connection, &["query"]).await.expect("tools");
    assert_eq!(tools[0].spec().name, "loamz-data.query");
    let arguments = json!({"sql": "SELECT fare FROM taxi.main.trips", "output": "file"});
    let answer = tools[0].call("operation", arguments).await?;
    Ok(serde_json::from_str(&answer.output.text).expect("a receipt"))
}

#[tokio::test]
async fn python_gets_a_file_that_data_is_asked_about_again() {
    let revoked = Arc::new(AtomicBool::new(false));
    let data = data_with(&STREAM, revoked.clone()).await;
    let files = Arc::new(Delivered::default());

    // The model is told where the file is and what is in it, never the rows.
    let receipt = query(&data, &files).await.expect("a receipt");
    let columns = json!([{"name": "fare", "type": "Float64"}]);
    assert_eq!(
        receipt,
        json!({"schema": columns, "rows": 2, "path": "/workspace/result.arrow"})
    );

    let kept = files.0.lock().await;
    assert!(kept[0].check_access().await.is_ok());
    revoked.store(true, Ordering::SeqCst);
    assert!(kept[0].check_access().await.is_err());
}

#[tokio::test]
async fn a_stream_that_was_cut_is_refused() {
    let data = data_with(&STREAM[..12], Arc::default()).await;
    let files = Arc::new(Delivered::default());
    assert!(query(&data, &files).await.is_err());
    assert!(files.0.lock().await.is_empty());
}
