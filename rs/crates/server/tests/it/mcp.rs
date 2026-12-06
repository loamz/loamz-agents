#![allow(clippy::expect_used)]
use crate::common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    middleware::{Next, from_fn},
    response::{IntoResponse, Response},
};
use common::{Mode, server_with_mcp, token};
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

struct Library;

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
    let mcp = StreamableHttpService::new(
        || Ok(Library),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default(),
    );
    let router = Router::new()
        .route_service("/mcp", mcp)
        .layer(from_fn(authenticate));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind MCP");
    let address = listener.local_addr().expect("address");
    let task = tokio::spawn(async move { axum::serve(listener, router).await.expect("serve MCP") });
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
    let thread = s
        .call(
            "POST",
            &format!("{base}/threads"),
            Some(&ana),
            Some(json!({
                "title":"Reading","agent_id":agent.json()["id"]
            })),
        )
        .await;
    assert_eq!(thread.status, StatusCode::CREATED, "{}", thread.body);
    let thread = thread.json();
    let thread = thread["id"].as_str().expect("thread id");
    let run = s
        .call(
            "POST",
            &format!("{base}/threads/{thread}/messages"),
            Some(&ana),
            Some(json!({"text":"Greet Ada"})),
        )
        .await;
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
