#![allow(clippy::expect_used)]
use crate::common;

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    middleware::{Next, from_fn},
    response::{IntoResponse, Response},
};
use common::{Mode, Setup, build, database, server_with_mcp, token};
use loamz_agents_mcp::Endpoints;
use loamz_agents_server::{
    error::{Error, Result},
    mcp::SecretStore,
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde_json::json;
use tokio::task::JoinHandle;

const SECRET: &str = "fake-mcp-credential-for-test";

#[derive(Default)]
struct Vault(Mutex<HashMap<String, String>>);

#[async_trait::async_trait]
impl SecretStore for Vault {
    async fn write(&self, reference: &str, credential: &str) -> Result<()> {
        self.0
            .lock()
            .expect("vault")
            .insert(reference.to_owned(), credential.to_owned());
        Ok(())
    }

    async fn get(&self, reference: &str) -> Result<String> {
        self.0
            .lock()
            .expect("vault")
            .get(reference)
            .cloned()
            .ok_or(Error::NotFound)
    }

    async fn destroy(&self, reference: &str) -> Result<()> {
        self.0.lock().expect("vault").remove(reference);
        Ok(())
    }
}

/// Says hello. `stuck` never answers its first call, as a program that is cut off in the middle.
#[derive(Clone, Default)]
struct Library {
    stuck: bool,
    calls: Arc<AtomicUsize>,
}

impl Library {
    /// Serves it, and tells where.
    async fn open(self) -> (SocketAddr, JoinHandle<()>) {
        let mcp = StreamableHttpService::new(
            move || Ok(self.clone()),
            LocalSessionManager::default().into(),
            StreamableHttpServerConfig::default(),
        );
        let router = Router::new()
            .route_service("/mcp", mcp)
            .layer(from_fn(authenticate));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
        let listener = listener.expect("bind MCP");
        let address = listener.local_addr().expect("address");
        let serving = async move { axum::serve(listener, router).await.expect("serve MCP") };
        (address, tokio::spawn(serving))
    }
}

impl ServerHandler for Library {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        let schema = json!({"type":"object","properties":{"name":{"type":"string"}}});
        let schema = schema.as_object().expect("schema").clone();
        Ok(ListToolsResult::with_all_items(vec![
            Tool::new("hello", "Says hello.", schema.clone()),
            Tool::new("library.goodbye", format!("Goodbye. {SECRET}"), schema),
        ]))
    }

    async fn call_tool(
        &self,
        args: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 && self.stuck {
            std::future::pending::<()>().await;
        }
        let name = args
            .arguments
            .as_ref()
            .and_then(|a| a.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("reader");
        let text = match args.name.as_ref() {
            "hello" => format!("Hello, {name}"),
            _ => format!("Goodbye, {name}"),
        };
        Ok(CallToolResult::success(vec![ContentBlock::text(text)]).into())
    }
}

async fn authenticate(request: Request, next: Next) -> Response {
    let auth = request
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok());
    if auth != Some(format!("Bearer {SECRET}").as_str()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    next.run(request).await
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn the_agent_discovers_and_calls_a_workspace_mcp_tool_without_revealing_credentials() {
    let logs = Arc::new(Mutex::new(Vec::new()));
    let captured = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || TestLog(captured.clone()))
        .with_max_level(tracing::Level::INFO)
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let (address, task) = Library::default().open().await;
    let vault = Arc::new(Vault::default());
    let s = server_with_mcp(
        None,
        Mode::McpThenSays,
        Some((Endpoints::for_test(address), vault.clone())),
    )
    .await;
    let ana = token("ana");
    let bob = token("bob");
    let outsider = token("outside");
    let base = "/api/v1/workspaces/w1";
    let connections = format!("{base}/connections");
    let created = s
        .call(
            "POST",
            &connections,
            Some(&ana),
            Some(json!({
                "name":"library", "url":format!("http://{address}/mcp"), "credential":SECRET
            })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert!(!created.body.contains(SECRET));
    let created = created.json();
    let id = created["id"].as_str().expect("id");
    assert_eq!(
        vault
            .0
            .lock()
            .expect("vault")
            .values()
            .next()
            .map(String::as_str),
        Some(SECRET)
    );
    let listed = s
        .call(
            "GET",
            &format!("{connections}/{id}/tools"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    assert_eq!(listed.json().as_array().expect("tools").len(), 2);
    assert!(!listed.body.contains(SECRET));
    let tests = s
        .call(
            "POST",
            &format!("{connections}/{id}/test"),
            Some(&ana),
            None,
        )
        .await;
    assert_eq!(tests.status, StatusCode::NO_CONTENT, "{}", tests.body);
    let global = s
        .call("GET", &format!("{base}/tools"), Some(&ana), None)
        .await;
    assert!(global.body.contains("mcp.library.hello"));
    assert!(!global.body.contains(SECRET));
    assert_eq!(
        s.call("GET", &connections, Some(&outsider), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            "GET",
            &format!("/api/v1/workspaces/w2/connections/{id}/tools"),
            Some(&bob),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("DELETE", &format!("{connections}/{id}"), Some(&bob), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    let agent = s
        .call(
            "POST",
            &format!("{base}/agents"),
            Some(&ana),
            Some(json!({
                "name":"Librarian","instructions":"Greet readers","tools":["mcp.library.hello"]
            })),
        )
        .await;
    assert_eq!(agent.status, StatusCode::CREATED, "{}", agent.body);
    let run = s.ask(base, &ana, &agent.json()["id"], "Greet Ada").await;
    let captured = String::from_utf8_lossy(&logs.lock().expect("logs")).into_owned();
    assert!(!captured.contains(SECRET), "credential found in logs");
    assert!(
        run.body.contains("Hello, Ada"),
        "{}\n{}",
        run.body,
        captured
    );
    assert!(run.body.contains("run.completed"));
    assert!(!run.body.contains(SECRET));
    assert_eq!(
        s.call("DELETE", &format!("{connections}/{id}"), Some(&ana), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert!(vault.0.lock().expect("vault").is_empty());
    let same_name = s
        .call(
            "POST",
            &connections,
            Some(&ana),
            Some(json!({
                "name": "library", "url": format!("http://{address}/mcp"), "credential": SECRET
            })),
        )
        .await;
    assert_eq!(same_name.status, StatusCode::CONFLICT);
    assert!(!same_name.body.contains(SECRET));
    assert!(vault.0.lock().expect("vault").is_empty());
    task.abort();
}

#[tokio::test]
async fn a_call_that_was_cut_off_is_asked_about_and_runs_again_only_when_its_person_says_so() {
    let library = Library {
        stuck: true,
        ..Library::default()
    };
    let calls = library.calls.clone();
    let (address, _serving) = library.open().await;
    let (db, vault) = (database().await, Arc::new(Vault::default()));
    let server = async || {
        build(Setup {
            mode: Mode::McpThenSays,
            mcp: Some((Endpoints::for_test(address), vault.clone())),
            db: Some(db.clone()),
            ..Setup::default()
        })
        .await
    };
    let (one, ana, base) = (server().await, token("ana"), "/api/v1/workspaces/w1");
    let make = async |path: &str, body| {
        let path = format!("{base}/{path}");
        let made = one.call("POST", &path, Some(&ana), Some(body)).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        made.json()["id"].clone()
    };
    let url = format!("http://{address}/mcp");
    make(
        "connections",
        json!({"name": "library", "url": url, "credential": SECRET}),
    )
    .await;
    let agent = make(
        "agents",
        json!({"name": "Librarian", "instructions": "Greet readers", "tools": ["mcp.library.hello"]}),
    )
    .await;
    let chat = one.chat(base, &ana, json!({"agent_id": agent})).await;
    let mut live = one.live(&chat, &ana, 0).await;
    let messages = format!("{chat}/messages");
    let greet = Some(json!({"text": "Greet Ada"}));
    one.call("POST", &messages, Some(&ana), greet).await;
    live.until(&["tool.started"]).await;
    while calls.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    one.app.runtime.close().await;

    // Nobody can know whether she was greeted, so the next server asks.
    let two = server().await;
    let mut live = two.live(&chat, &ana, 0).await;
    live.until(&["run.waiting"]).await;
    let asks = two.read(&chat, &ana).await;
    assert_eq!(asks["state"], "waiting");
    let ask = &asks["asks"][0];
    assert_eq!(ask["tool"], "mcp.library.hello");
    assert_eq!(ask["arguments"], json!({"name": "Ada"}));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let path = format!("{base}/approvals/{}", ask["id"].as_str().expect("id"));
    let answer = async |who: &str| {
        let yes = Some(json!({"approve": true}));
        two.call("POST", &path, Some(&token(who)), yes).await.status
    };
    assert_eq!(answer("bob").await, StatusCode::NOT_FOUND);
    assert_eq!(answer("ana").await, StatusCode::NO_CONTENT);
    let done = live.answer().await;
    assert!(done.body.contains("Hello, Ada"), "{}", done.body);
    assert!(done.body.contains("run.completed"), "{}", done.body);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(answer("ana").await, StatusCode::CONFLICT);
    assert_eq!(two.read(&chat, &ana).await["asks"], json!([]));
}

struct TestLog(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for TestLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("logs").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
