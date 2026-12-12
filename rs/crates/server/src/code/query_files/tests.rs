#![allow(clippy::unwrap_used)]

use super::*;
use arrow_ipc::writer::StreamWriter;
use arrow_schema::{DataType, Field, Schema};
use async_trait::async_trait;
use axum::{Json, Router, http::StatusCode, routing::get};
use loamz_sandbox::Session;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct Runner {
    revoke: Arc<AtomicBool>,
    revoke_on_exec: AtomicBool,
    closed: std::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl CodeRunner for Runner {
    async fn open(&self, request: OpenSession) -> Result<Session, Error> {
        if request.id != "conversation" {
            assert_eq!(request.mounts.len(), 1);
            assert_eq!(
                request.mounts[0].source,
                format!("query-files/{}", request.id)
            );
            assert_eq!(request.mounts[0].target, "/workspace");
            assert!(request.mounts[0].read_only);
        }
        Ok(Session { id: request.id })
    }

    async fn exec(&self, id: &str, _: ExecRequest) -> Result<ExecResult, Error> {
        if self.revoke_on_exec.load(Ordering::SeqCst) {
            self.revoke.store(true, Ordering::SeqCst);
        }
        Ok(ExecResult {
            ok: true,
            stdout: id.into(),
            stderr: String::new(),
            truncated: false,
            files: vec![],
        })
    }

    async fn close(&self, id: &str) -> Result<(), Error> {
        self.closed.lock().unwrap().push(id.into());
        Ok(())
    }
}

async fn data_fixture(
    revoke: Arc<AtomicBool>,
    bytes: Vec<u8>,
) -> (Arc<Data>, tokio::task::JoinHandle<()>) {
    use crate::platform::data::Exchange;
    let router = Router::new()
        .route(
            "/runs/approved",
            get(move || {
                let revoke = revoke.clone();
                async move {
                    if revoke.load(Ordering::SeqCst) {
                        (StatusCode::NOT_FOUND, Json(Value::Null))
                    } else {
                        (
                            StatusCode::OK,
                            Json(json!({"result_access":"available","state":"succeeded"})),
                        )
                    }
                }
            }),
        )
        .route(
            "/runs/approved/result",
            get(move |headers: axum::http::HeaderMap| {
                let bytes = bytes.clone();
                async move {
                    assert_eq!(headers["authorization"], "Bearer scoped");
                    assert_eq!(headers["x-loamz-catalogs"], "taxi");
                    assert_eq!(headers["accept"], ARROW_STREAM);
                    ([("content-type", ARROW_STREAM)], bytes)
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let data = Data::new(
        &format!("http://{addr}"),
        "",
        Exchange {
            endpoint: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
        },
    );
    (Arc::new(data), server)
}

#[tokio::test]
async fn file_run_switches_interpreters_and_discards_output_after_revocation() {
    let runner = Arc::new(Runner::default());
    let shared = std::env::temp_dir().join(Uuid::new_v4().to_string());
    fs::create_dir(&shared).unwrap();
    let files = QueryFiles::open(&shared, runner.as_ref()).await.unwrap();
    let run = files.run();
    let code = Arc::new(super::super::Code::new(runner.clone(), None));
    let conversation = super::super::Session::Conversation("conversation".into());
    let tool = code.tool_for_run("workspace", &conversation, Some(run.clone()));
    let call = || tool.call(json!({"code":"print('hello')"}));
    assert!(call().await.unwrap().contains("conversation"));

    let schema = Schema::new(vec![Field::new("fare", DataType::Float64, false)]);
    let mut writer = StreamWriter::try_new(Vec::new(), &schema).unwrap();
    writer.finish().unwrap();
    let bytes = writer.into_inner().unwrap();
    let size = bytes.len();
    let (data, server) = data_fixture(runner.revoke.clone(), bytes).await;
    let result =
        json!({"columns":[{"name":"fare","type":"Float64"}],"export":{"bytes": size,"rows":0}});
    let receipt = run
        .deliver(
            &mut *run.lock().await,
            Source {
                data,
                token: "scoped".into(),
                catalogs: vec!["taxi".into()],
                path: "/runs/approved".into(),
            },
            &result,
        )
        .await
        .unwrap();
    let receipt_json: Value = serde_json::from_str(&receipt).unwrap();
    assert_eq!(receipt_json.as_object().unwrap().len(), 3);
    assert_eq!(run.lock().await.used, size + receipt.len());
    let filename = Path::new(receipt_json["path"].as_str().unwrap())
        .file_name()
        .unwrap();
    let folder = run.root.join(&run.id);
    assert_eq!(
        fs::metadata(folder.join(filename)).unwrap().len(),
        size as u64
    );
    assert!(call().await.unwrap().contains(&run.id));
    runner.revoke_on_exec.store(true, Ordering::SeqCst);
    assert!(call().await.is_err());
    assert!(!folder.exists());
    assert!(
        call().await.is_err(),
        "a revoked file run must not fall back"
    );
    assert_eq!(*runner.closed.lock().unwrap(), vec![run.id.clone()]);
    assert!(
        code.tool_for_run("workspace", &conversation, Some(files.run()))
            .call(json!({"code":"print('hello')"}))
            .await
            .unwrap()
            .contains("conversation")
    );

    // Run folders and an interrupted staging file are cleaned following a restart.
    let leftover = files.run();
    fs::create_dir(files.root.join(&leftover.id)).unwrap();
    let pending = files.root.join(format!("{}.pending", leftover.id));
    fs::write(&pending, b"abandoned").unwrap();
    drop(files);
    let reopened = QueryFiles::open(&shared, runner.as_ref()).await.unwrap();
    assert!(!reopened.root.join(&leftover.id).exists());
    assert!(!pending.exists());
    assert!(runner.closed.lock().unwrap().contains(&leftover.id));
    drop(reopened);
    fs::remove_dir_all(shared).unwrap();
    server.abort();
}

#[tokio::test]
async fn concurrent_reservations_share_the_run_budget() {
    let run = FileRun {
        id: String::new(),
        root: PathBuf::new(),
        state: Mutex::new(Delivery::default()),
    };
    let (first, second) = tokio::join!(async { run.lock().await.charge(BUDGET - 1) }, async {
        run.lock().await.charge(BUDGET - 1)
    });
    assert_ne!(first.is_ok(), second.is_ok());
    assert_eq!(run.lock().await.used, BUDGET - 1);
}
