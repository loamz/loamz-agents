//! A server in the test's own process: a real router, a real SQLite database, tokens signed with a key the server is given, and a model
//! written for the test (the kernel's `Model` trait is the seam; the real vendor is tried by the provider crate's ignored test).
#![allow(
    dead_code,
    clippy::expect_used,
    clippy::type_complexity,
    clippy::unnecessary_wraps,
    clippy::must_use_candidate,
    clippy::doc_markdown,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::unnecessary_literal_bound
)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use aws_lc_rs::{
    encoding::{AsDer, Pkcs8V1Der},
    rsa::{KeyPair, KeySize},
    signature::KeyPair as _,
};
use axum::{
    Json,
    extract::{Path as UrlPath, State as UrlState},
    http::HeaderMap,
    routing::{get, post},
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use http_body_util::BodyExt;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use loamz_agents_kernel::{
    Model, ModelEvent, ModelRequest, Role, ToolCall, TurnLimits, Usage, model::ModelStream,
};
use loamz_agents_knowledge::{EmbedError, Embedder};
use loamz_agents_runtime::{Lives, Places, Runtime, Timing};
use loamz_agents_server::{
    auth::Verifier,
    knowledge::KnowledgeApi,
    platform::{
        LoamzData, LocalFiles, Platform, Standalone, Workspaces,
        data::{Data, Exchange},
    },
    router,
    sessions::{Peers, SignIns},
    state::{App, Shared},
    web::Web,
};
use loamz_agents_stores::{
    Agents, Audit, Budgets, Connections, Db, Eraser, Feed, Identities, Knowledge, Sessions, Tasks,
    Workflows,
};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tower::ServiceExt;

pub const ISSUER: &str = "http://keycloak.test/realms/loamz";
pub const AUDIENCE: &str = "loamz-agents";

/// Nothing in a test waits for seconds.
const QUICK: Timing = Timing {
    beat: Duration::from_millis(200),
    look: Duration::from_millis(50),
    grace: Duration::from_millis(500),
};

struct Keys {
    good_pem: String,
    other_pem: String,
    jwks: String,
}

fn pem(key: &KeyPair) -> String {
    let der = AsDer::<Pkcs8V1Der>::as_der(key).expect("der");
    format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(der.as_ref())
    )
}

fn keys() -> &'static Keys {
    static KEYS: OnceLock<Keys> = OnceLock::new();
    KEYS.get_or_init(|| {
        let good = KeyPair::generate(KeySize::Rsa2048).expect("key");
        let other = KeyPair::generate(KeySize::Rsa2048).expect("key");
        let public = good.public_key();
        let jwks = json!({"keys": [{
            "kty": "RSA", "kid": "k1", "use": "sig", "alg": "RS256",
            "n": URL_SAFE_NO_PAD.encode(public.modulus().big_endian_without_leading_zero()),
            "e": URL_SAFE_NO_PAD.encode(public.exponent().big_endian_without_leading_zero()),
        }]});
        Keys {
            good_pem: pem(&good),
            other_pem: pem(&other),
            jwks: jwks.to_string(),
        }
    })
}

fn sign(pem: &str, sub: &str, aud: &str, exp_in: i64) -> String {
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_secs(),
    )
    .expect("secs");
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("k1".into());
    encode(
        &header,
        &json!({"sub": sub, "iss": ISSUER, "aud": aud, "exp": now + exp_in, "name": sub}),
        &EncodingKey::from_rsa_pem(pem.as_bytes()).expect("pem"),
    )
    .expect("token")
}

/// A speech provider that answers what it was given, so a test can see what reached it.
pub struct StubVoice;

#[async_trait::async_trait]
impl loamz_agents_kernel::Voice for StubVoice {
    async fn transcribe(
        &self,
        audio: Vec<u8>,
        filename: &str,
        hints: &loamz_agents_kernel::Hints,
    ) -> Result<String, loamz_agents_kernel::VoiceError> {
        if audio.is_empty() {
            return Err(loamz_agents_kernel::VoiceError::Invalid(
                "the recording is empty".into(),
            ));
        }
        Ok(format!(
            "{} bytes of {filename} in {}",
            audio.len(),
            hints.language.as_deref().unwrap_or("any language")
        ))
    }

    async fn speak(
        &self,
        say: &loamz_agents_kernel::Say,
    ) -> Result<loamz_agents_kernel::Speech, loamz_agents_kernel::VoiceError> {
        if say.text == "refuse" {
            return Err(loamz_agents_kernel::VoiceError::Unavailable(
                "the speech provider refused the key".into(),
            ));
        }
        let parts = [say.text.clone().into_bytes(), b" (spoken)".to_vec()];
        Ok(loamz_agents_kernel::Speech {
            content_type: "audio/mpeg".into(),
            chunks: Box::pin(futures_util::stream::iter(parts.map(Ok))),
        })
    }

    async fn realtime(
        &self,
        model: Option<&str>,
        _voice: Option<&str>,
    ) -> Result<loamz_agents_kernel::Realtime, loamz_agents_kernel::VoiceError> {
        Ok(loamz_agents_kernel::Realtime {
            client_secret: "ek_test".into(),
            expires_at: 1_900_000_000,
            model: model.unwrap_or("gpt-realtime").into(),
        })
    }
}

/// A token for `sub`, as the realm would sign it.
pub fn token(sub: &str) -> String {
    sign(&keys().good_pem, sub, AUDIENCE, 3600)
}
pub fn token_for_another_audience(sub: &str) -> String {
    sign(&keys().good_pem, sub, "loamz-data", 3600)
}
pub fn token_signed_by_another_key(sub: &str) -> String {
    sign(&keys().other_pem, sub, AUDIENCE, 3600)
}
pub fn expired_token(sub: &str) -> String {
    sign(&keys().good_pem, sub, AUDIENCE, -3600)
}

/// What a call to the fake Data server carried.
#[derive(Clone, Debug)]
pub struct Seen {
    pub path: String,
    pub authorization: String,
    /// The narrowing header; `None` when it was not sent at all.
    pub catalogs: Option<String>,
}

/// What a model call was given, and how the model behaves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Says how many messages it was given.
    Count,
    /// Asks for the `query` tool on its first turn, then says what the tool answered.
    QueriesThenSays,
    SearchesThenSays,
    /// Opens a page of an imported document, then says what the tool answered.
    ViewsPageThenSays,
    /// Opens a picture of the conversation, then says what the tool answered.
    ViewsFileThenSays,
    McpThenSays,
    /// Asks for `run_python`, then says what it answered.
    RunsPythonThenSays,
    ReadsSkillThenSays,
    WebSearchThenSays,
    /// Asks the first always-on agent it may ask, when a person wrote; otherwise counts.
    AsksAgentThenSays,
}

pub struct Scripted {
    pub gate: Option<Arc<Notify>>,
    pub mode: Mode,
    pub requests: Arc<Mutex<Vec<ModelRequest>>>,
}

impl Model for Scripted {
    fn name(&self) -> &str {
        "scripted"
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.requests.lock().expect("lock").push(request.clone());
        let gate = self.gate.clone();
        let last_is_tool = request
            .messages
            .last()
            .is_some_and(|m| m.role == Role::Tool);
        if self.mode == Mode::AsksAgentThenSays {
            return ask_agent(&request, gate);
        }
        if self.mode != Mode::Count && !request.tools.is_empty() {
            if last_is_tool {
                let said = format!(
                    "the data said: {}",
                    request.messages.last().expect("last").text
                );
                return Box::pin(futures_util::stream::iter(vec![
                    Ok(ModelEvent::Delta(said)),
                    Ok(ModelEvent::Done(Usage {
                        input_tokens: 4,
                        output_tokens: 2,
                        cached_tokens: 0,
                    })),
                ]));
            }
            let (name, arguments) = if self.mode == Mode::RunsPythonThenSays {
                ("run_python", json!({"code": "print(6 * 7)"}))
            } else if self.mode == Mode::SearchesThenSays {
                ("search_knowledge", json!({"question": "tulips"}))
            } else if self.mode == Mode::ViewsPageThenSays {
                (
                    "view_page",
                    json!({"source": "flowers/report.pdf", "page": 1}),
                )
            } else if self.mode == Mode::ViewsFileThenSays {
                ("view_file", json!({"path": "/workspace/chart.png"}))
            } else if self.mode == Mode::McpThenSays {
                ("mcp.library.hello", json!({"name": "Ada"}))
            } else if self.mode == Mode::ReadsSkillThenSays {
                ("read_skill", json!({"name": "sales-playbook"}))
            } else if self.mode == Mode::WebSearchThenSays {
                (
                    "web_search",
                    json!({"query": "public statistics", "limit": 3}),
                )
            } else {
                ("query", json!({"sql": "SELECT n FROM shop.main.sales"}))
            };
            let call = ToolCall {
                id: "call_1".into(),
                name: name.into(),
                arguments,
            };
            return Box::pin(futures_util::stream::iter(vec![
                Ok(ModelEvent::Call(call)),
                Ok(ModelEvent::Done(Usage {
                    input_tokens: 3,
                    output_tokens: 1,
                    cached_tokens: 0,
                })),
            ]));
        }
        let said = format!("{} messages", request.messages.len());
        Box::pin(gated(gate, said))
    }
}

/// Asks the first agent `ask_agent` offers what a person wrote, and says what came back; to anything else it counts.
fn ask_agent(request: &ModelRequest, gate: Option<Arc<Notify>>) -> ModelStream {
    let last = request.messages.last().expect("a message");
    let offered = request.tools.iter().find(|t| t.name == "ask_agent");
    let first = offered.and_then(|t| t.parameters["properties"]["agent_id"]["enum"][0].as_str());
    let a_person_wrote = last.role == Role::User && !last.text.starts_with('[');
    let usage = Usage {
        input_tokens: 3,
        output_tokens: 1,
        cached_tokens: 0,
    };
    match (first, a_person_wrote, last.role == Role::Tool) {
        (Some(agent), true, _) => {
            let call = ToolCall {
                id: "call_ask".into(),
                name: "ask_agent".into(),
                arguments: json!({"agent_id": agent, "question": last.text}),
            };
            Box::pin(futures_util::stream::iter(vec![
                Ok(ModelEvent::Call(call)),
                Ok(ModelEvent::Done(usage)),
            ]))
        }
        (_, _, true) => Box::pin(futures_util::stream::iter(vec![
            Ok(ModelEvent::Delta(format!("the tool said: {}", last.text))),
            Ok(ModelEvent::Done(usage)),
        ])),
        _ => Box::pin(gated(gate, format!("{} messages", request.messages.len()))),
    }
}

fn gated(
    gate: Option<Arc<Notify>>,
    said: String,
) -> impl futures_util::Stream<Item = Result<ModelEvent, loamz_agents_kernel::ModelError>> + Send {
    futures_util::stream::unfold(0u8, move |step| {
        let gate = gate.clone();
        let said = said.clone();
        async move {
            match step {
                0 => Some((Ok(ModelEvent::Delta("you gave ".into())), 1)),
                1 => {
                    if let Some(g) = gate {
                        g.notified().await;
                    }
                    Some((Ok(ModelEvent::Delta(said)), 2))
                }
                2 => Some((
                    Ok(ModelEvent::Done(Usage {
                        input_tokens: 7,
                        output_tokens: 3,
                        cached_tokens: 0,
                    })),
                    3,
                )),
                _ => None,
            }
        }
    })
}

fn subject_of(jwt: &str) -> String {
    let payload = jwt.split('.').nth(1).unwrap_or_default();
    let bytes = URL_SAFE_NO_PAD.decode(payload).unwrap_or_default();
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| v["sub"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Who belongs to which workspace, as the fake Data says.
fn spaces_of(sub: &str) -> Value {
    match sub {
        "ana" => json!([{"id": "w1", "role": "admin"}]),
        "bob" => json!([{"id": "w1", "role": "member"}, {"id": "w2", "role": "member"}]),
        "carol" => json!([{"id": "w1", "role": "viewer"}]),
        _ => json!([]),
    }
}

#[derive(Clone)]
struct FakeData {
    seen: Arc<Mutex<Vec<Seen>>>,
}

fn note(app: &FakeData, path: &str, headers: &HeaderMap) {
    app.seen.lock().expect("lock").push(Seen {
        path: path.to_owned(),
        authorization: headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned(),
        catalogs: headers
            .get("x-loamz-catalogs")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned),
    });
}

async fn listen(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
    format!("http://{addr}")
}

/// A stand-in for Keycloak's token endpoint (the exchange) and for Loamz Data (membership, tables, statements). The real ones are tried by
/// the end-to-end run against the development stack.
async fn fake_world(
    seen: Arc<Mutex<Vec<Seen>>>,
    forms: Arc<Mutex<Vec<HashMap<String, String>>>>,
) -> (String, String) {
    let keycloak = Router::new().route(
        "/protocol/openid-connect/token",
        post(
            move |axum::Form(form): axum::Form<HashMap<String, String>>| {
                let forms = forms.clone();
                async move {
                    let subject = form.get("subject_token").cloned().unwrap_or_default();
                    forms.lock().expect("lock").push(form);
                    Json(json!({"access_token": format!("dt:{subject}")}))
                }
            },
        ),
    );
    let data = FakeData { seen };
    let api = Router::new()
        .route(
            "/api/v1/workspaces/{ws}",
            get(|UrlState(d): UrlState<FakeData>, UrlPath(ws): UrlPath<String>, headers: HeaderMap| async move {
                note(&d, "/workspace", &headers);
                // A Data service principal of w1 signs in with its own token.
                if headers.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer lsp_w1") && ws == "w1" {
                    return (axum::http::StatusCode::OK, Json(json!({"id": ws, "role": "user"})));
                }
                let token = headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer dt:")).unwrap_or_default().to_owned();
                match spaces_of(&subject_of(&token)).as_array().and_then(|a| a.iter().find(|w| w["id"] == ws.as_str()).cloned()) {
                    Some(w) => (axum::http::StatusCode::OK, Json(json!({"id": ws, "role": acting_role(&w["role"]), "person_admin": w["role"] == "admin"}))),
                    None => (axum::http::StatusCode::NOT_FOUND, Json(json!({"detail": "not found"}))),
                }
            }),
        )
        .route(
            "/api/v1/workspaces/{ws}/events",
            get(|UrlState(d): UrlState<FakeData>, UrlPath(ws): UrlPath<String>, axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>, headers: HeaderMap| async move {
                note(&d, "/events", &headers);
                if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer lsp_w1") || ws != "w1" {
                    return (StatusCode::NOT_FOUND, Json(json!({"detail": "not found"})));
                }
                // Nothing happened before the first look; then a table was committed, once.
                let page = match q.get("after").map(String::as_str) {
                    None => json!({"items": [], "next": "1:a"}),
                    Some("1:a") => json!({"items": [{"id": "e1", "ts_ms": 2, "kind": "table.committed", "subject": {"type": "table", "id": "t1", "name": "sales"}, "detail": ""}], "next": "2:b"}),
                    Some(other) => json!({"items": [], "next": other}),
                };
                (StatusCode::OK, Json(page))
            }),
        )
        .route(
            "/api/v1/workspaces/{ws}/securables",
            get(|UrlState(d): UrlState<FakeData>, UrlPath(_): UrlPath<String>, axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>, headers: HeaderMap| async move {
                note(&d, "/securables", &headers);
                let items = match q.get("parent_id").map(String::as_str) {
                    None => json!([{"id": "c1", "name": "shop", "kind": "catalog"}]),
                    Some("c1") => json!([{"id": "s1", "name": "main", "kind": "schema"}]),
                    Some("s1") => json!([{"id": "t1", "name": "sales", "kind": "table"}]),
                    _ => json!([]),
                };
                Json(json!({"items": items}))
            }),
        )
        .route(
            "/api/v1/workspaces/{ws}/tables/{id}",
            get(|UrlState(d): UrlState<FakeData>, UrlPath((_, _)): UrlPath<(String, String)>, headers: HeaderMap| async move {
                note(&d, "/tables", &headers);
                Json(json!({"columns": [{"name": "n", "type": "bigint"}]}))
            }),
        )
        .route(
            "/api/v1/workspaces/{ws}/sql/statements",
            post(|UrlState(d): UrlState<FakeData>, UrlPath(_): UrlPath<String>, headers: HeaderMap, Json(body): Json<Value>| async move {
                note(&d, "/sql/statements", &headers);
                if body["sql"].as_str().is_some_and(|s| s.contains("secret")) {
                    return (axum::http::StatusCode::NOT_FOUND, Json(json!({"detail": "secret.main.x was not found, or you may not read it"})));
                }
                (axum::http::StatusCode::OK, Json(json!({"id": "r1", "state": "succeeded", "result": {"columns": [{"name": "n", "type": "bigint"}], "rows": [[42]], "truncated": false}})))
            }),
        )
        // The document reader's one call.
        .route("/v1/extract",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer reader-token") {
                    return (StatusCode::UNAUTHORIZED, Json(Value::Null));
                }
                assert!(body["content_base64"].as_str().is_some_and(|c| !c.is_empty()));
                let answer = match body["filename"].as_str() {
                    Some("report.pdf") => json!({"success": true, "markdown": "<!-- page 1 -->\n\nOrchids need shade.", "pages": [{"page_number": 1}, {"page_number": 2, "needs_ocr": true}]}),
                    _ => json!({"success": false, "error": "this file is damaged"}),
                };
                (StatusCode::OK, Json(answer))
            }),
        )
        .route("/v1/render",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body["page"], 1);
                "drawn page"
            }),
        )
        .route("/api/v1/workspaces/{ws}/volumes/{volume}/files",
            get(|headers: HeaderMap| async move {
                if !volume_read(&headers) {
                    return (StatusCode::NOT_FOUND, Json(Value::Null));
                }
                (StatusCode::OK, Json(json!({"items": [{"path": "flowers/tulips.md", "size": 25}, {"path": "flowers/report.pdf", "size": 25}, {"path": "flowers/scan.pdf", "size": 25}, {"path": "flowers/song.mp3", "size": 25}, {"path": "notes/private.md", "size": 25}]})))
            }),
        )
        .route("/api/v1/workspaces/{ws}/volumes/{volume}/files/{*path}",
            get(|headers: HeaderMap| async move {
                if volume_read(&headers) {
                    (StatusCode::OK, "Red tulips bloom in spring.")
                } else {
                    (StatusCode::NOT_FOUND, "")
                }
            }),
        )
        .with_state(data);
    (listen(keycloak).await, listen(api).await)
}

pub struct Server {
    pub router: Router,
    pub app: Shared,
    /// What Data was asked, in order.
    pub seen: Arc<Mutex<Vec<Seen>>>,
    /// The forms the token endpoint received.
    pub exchanges: Arc<Mutex<Vec<HashMap<String, String>>>>,
    /// What the model was given each time.
    pub requests: Arc<Mutex<Vec<ModelRequest>>>,
    /// Where a standalone server keeps files.
    pub folders: std::path::PathBuf,
}

type Mcp = Option<(
    loamz_agents_mcp::Endpoints,
    Arc<dyn loamz_agents_server::mcp::SecretStore>,
)>;

/// What a test's server is made of. Left out: with Loamz Data, a model that counts, and a database of its own.
pub struct Setup {
    pub gate: Option<Arc<Notify>>,
    pub mode: Mode,
    pub mcp: Mcp,
    /// Without Loamz Data: its own workspaces, `ana` the installation's admin.
    pub alone: bool,
    pub web: Web,
    pub runner: Option<Arc<dyn loamz_sandbox::CodeRunner>>,
    /// Shared with another server.
    pub db: Option<Db>,
    /// Where the other servers reach this one.
    pub address: String,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            gate: None,
            mode: Mode::Count,
            mcp: None,
            alone: false,
            web: Web::default(),
            runner: None,
            db: None,
            address: String::new(),
        }
    }
}

pub async fn server(gate: Option<Arc<Notify>>) -> Server {
    server_with(gate, Mode::Count).await
}

pub async fn server_with(gate: Option<Arc<Notify>>, mode: Mode) -> Server {
    server_with_mcp(gate, mode, None).await
}

pub async fn server_with_mcp(gate: Option<Arc<Notify>>, mode: Mode, mcp: Mcp) -> Server {
    let setup = Setup::default();
    build(Setup {
        gate,
        mode,
        mcp,
        ..setup
    })
    .await
}

/// A server with no Loamz Data: its own workspaces, `ana` the installation's admin.
pub async fn standalone(mode: Mode) -> Server {
    let alone = true;
    build(Setup {
        mode,
        alone,
        ..Setup::default()
    })
    .await
}

/// A server without Data whose code interpreter is `runner`.
pub async fn standalone_with_code(runner: Arc<dyn loamz_sandbox::CodeRunner>) -> Server {
    build(Setup {
        mode: Mode::RunsPythonThenSays,
        alone: true,
        runner: Some(runner),
        ..Setup::default()
    })
    .await
}

pub async fn server_with_web(mode: Mode, web: Web) -> Server {
    build(Setup {
        mode,
        web,
        ..Setup::default()
    })
    .await
}

/// A database of its own: a file, or a schema of the PostgreSQL that the environment names.
pub async fn database() -> Db {
    let file = scratch().join(format!("{}.db", uuid_like()));
    let url = std::env::var("LOAMZ_TEST_POSTGRES")
        .unwrap_or_else(|_| format!("sqlite:{}?mode=rwc", file.display()));
    Db::connect_scratch(&url).await.expect("db")
}

fn scratch() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("loamz-agents-api-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    dir
}

pub async fn build(setup: Setup) -> Server {
    let Setup {
        gate,
        mode,
        mcp,
        alone,
        web,
        runner,
        db,
        address,
    } = setup;
    let db = match db {
        Some(shared) => shared,
        None => database().await,
    };
    let verifier = Verifier::new(ISSUER, AUDIENCE);
    verifier.set_keys(&keys().jwks).expect("keys");
    let seen = Arc::new(Mutex::new(vec![]));
    let exchanges = Arc::new(Mutex::new(vec![]));
    let requests = Arc::new(Mutex::new(vec![]));
    let (keycloak, data) = fake_world(seen.clone(), exchanges.clone()).await;
    let mcp = Arc::new(match mcp {
        Some((endpoints, secrets)) => loamz_agents_server::mcp::Mcp::with_endpoints(
            Connections::new(db.clone()),
            endpoints,
            Some(secrets),
        ),
        None => loamz_agents_server::mcp::Mcp::new(Connections::new(db.clone()), vec![], None),
    });
    let folders = scratch().join(format!("files-{}", uuid_like()));
    let platform: Arc<dyn Platform> = if alone {
        let workspaces = Workspaces {
            directory: loamz_agents_stores::Directory::new(db.clone()),
            admins: vec!["ana".into()],
        };
        let files = LocalFiles::new(&folders, 4096).expect("files");
        Arc::new(Standalone::new(workspaces, Some(files)))
    } else {
        let client = Data::new(
            &data,
            "loamz-data",
            Exchange {
                endpoint: format!("{keycloak}/protocol/openid-connect/token"),
                client_id: "loamz-agents".into(),
                client_secret: "s3cret".into(),
            },
        );
        let identities = Identities::new(db.clone());
        Arc::new(LoamzData::new(client, identities, mcp.clone()))
    };
    let tasks = Tasks::new(db.clone()).at(address);
    let lane = |places| loamz_agents_runtime::Limits {
        places,
        time: Duration::from_secs(20),
    };
    let places = Places::new(lane(8), lane(8), lane(2));
    let app = Arc::new(App {
        web,
        skills: loamz_agents_stores::Skills::new(db.clone()),
        knowledge: KnowledgeApi {
            reader: Arc::new(loamz_agents_knowledge::Readers(vec![
                Arc::new(loamz_agents_knowledge::PlainText),
                Arc::new(loamz_agents_providers::HttpReader::new(
                    &data,
                    Some("reader-token".into()),
                )),
            ])),
            store: Knowledge::new(db.clone()),
            imports: loamz_agents_stores::Imports::new(db.clone()),
            embedder: Arc::new(TestEmbedder),
        },
        sessions: Sessions::new(db.clone()),
        runtime: Runtime::new(Arc::new(tasks.clone()), places, QUICK),
        tasks,
        lives: Lives::default(),
        sign_ins: SignIns::default(),
        peers: Peers::default(),
        turns: TurnLimits::default(),
        budgets: Budgets::new(db.clone()),
        events: loamz_agents_stores::Events::new(db.clone()),
        eraser: Eraser::new(db.clone()),
        feed: Feed::new(db.clone()),
        identities: Identities::new(db.clone()),
        installs: loamz_agents_stores::Installs::new(db.clone()),
        mcp,
        agents: Agents::new(db.clone()),
        approvals: loamz_agents_stores::Approvals::new(db.clone()),
        audit: Audit::new(db.clone()),
        triggers: loamz_agents_stores::Triggers::new(db.clone()),
        workflows: Workflows::new(db),
        voice: Arc::new(StubVoice),
        model: Arc::new(Scripted {
            gate,
            mode,
            requests: requests.clone(),
        }),
        verifier,
        code: runner.map(|runner| {
            Arc::new(loamz_agents_server::code::Code::new(
                runner,
                platform.uploads().cloned(),
            ))
        }),
        platform,
    });
    loamz_agents_server::work::start(&app).await;
    loamz_agents_server::events::spawn(app.clone(), std::time::Duration::from_millis(50));
    Server {
        router: router(app.clone()),
        app,
        seen,
        exchanges,
        requests,
        folders,
    }
}

/// A name no other test has. Tests run at once and two can read the same time from the clock, so it is random.
fn uuid_like() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub struct Reply {
    pub status: StatusCode,
    pub content_type: String,
    pub body: String,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    /// The `event:` names of a server-sent event stream, in order.
    pub fn events(&self) -> Vec<(String, Value)> {
        self.body
            .split("\n\n")
            .filter_map(|block| {
                let name = block
                    .lines()
                    .find_map(|l| l.strip_prefix("event:"))?
                    .trim()
                    .to_owned();
                let data = block.lines().find_map(|l| l.strip_prefix("data:"))?.trim();
                Some((name, serde_json::from_str(data).unwrap_or(Value::Null)))
            })
            .collect()
    }
}

impl Server {
    pub async fn call(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Reply {
        let mut req = Request::builder().method(method).uri(path);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .expect("request");
        self.send(req).await
    }

    /// A call whose body is raw bytes, as a recording or a file is.
    pub async fn call_bytes(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: &[u8],
    ) -> Reply {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/octet-stream");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        self.send(req.body(Body::from(body.to_vec())).expect("request"))
            .await
    }

    /// A call whose answer is not read yet.
    pub async fn open(&self, req: Request<Body>) -> axum::response::Response {
        self.router.clone().oneshot(req).await.expect("response")
    }

    async fn send(&self, req: Request<Body>) -> Reply {
        let response = self.open(req).await;
        let status = response.status();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        Reply {
            status,
            content_type,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }
}

struct TestEmbedder;

#[async_trait::async_trait]
impl Embedder for TestEmbedder {
    fn model(&self) -> &str {
        "word-bag"
    }

    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        Ok(texts
            .iter()
            .map(|text| {
                let mut v = vec![0.; 64];
                for term in text.split(|c: char| !c.is_alphanumeric()) {
                    let index = term.bytes().fold(0usize, |acc, b| {
                        (acc * 31 + usize::from(b.to_ascii_lowercase())) % v.len()
                    });
                    v[index] += 1.;
                }
                v
            })
            .collect())
    }
}

fn volume_read(headers: &HeaderMap) -> bool {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer dt:"))
        .unwrap_or_default();
    subject_of(token) == "ana" && headers.get("x-loamz-catalogs").is_none_or(|v| v == "c1")
}

/// What Data says of an agent acting for a person: the pair gets what both may do, and the agent is a plain member, so never an admin.
fn acting_role(person: &Value) -> &str {
    if person == "admin" {
        "user"
    } else {
        person.as_str().unwrap_or("user")
    }
}

/// Starts an import and waits for it to end; the finished job.
pub async fn imported(server: &Server, collection: &str, who: &str, body: Value) -> Value {
    let started = server
        .call(
            "POST",
            &format!("{collection}/import"),
            Some(who),
            Some(body),
        )
        .await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.body);
    let id = started.json()["id"].as_str().expect("job id").to_owned();
    eventually(EVENTUAL_TIMEOUT, || async {
        let job = server
            .call(
                "GET",
                &format!("{collection}/imports/{id}"),
                Some(who),
                None,
            )
            .await
            .json();
        (job["state"] != "running").then_some(job)
    })
    .await
}

/// Waits for an asynchronous test condition, with a default 30 second timeout at call sites.
pub const EVENTUAL_TIMEOUT: Duration = Duration::from_secs(30);

pub async fn eventually<T>(timeout: Duration, mut f: impl AsyncFnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(value) = f().await {
            return value;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "condition was not met within {timeout:?}"
        );
        tokio::time::sleep(remaining.min(Duration::from_millis(25))).await;
    }
}
