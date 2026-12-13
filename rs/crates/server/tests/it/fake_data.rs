//! A stand-in for Loamz Data, for Keycloak's token exchange and for the document reader. The real ones are tried by the end-to-end run
//! against the development stack.
#![allow(clippy::expect_used, clippy::too_many_lines)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path as UrlPath, State as UrlState},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use loamz_agents_loamz_data::{Data, Exchange, LoamzData};
use serde_json::{Value, json};

/// The token of the only service principal in the fake Data: it may read w1.
pub const PRINCIPAL: &str = "lsp_reader_of_w1";

/// What a call to the fake Data server carried.
#[derive(Clone, Debug)]
pub struct Seen {
    pub path: String,
    pub authorization: String,
    /// The narrowing header; `None` when it was not sent at all.
    pub catalogs: Option<String>,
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

async fn listen(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
    format!("http://{addr}")
}

/// Where the stand-ins are, and what they were asked.
#[derive(Default)]
pub struct FakeWorld {
    pub sign_in: String,
    pub data: String,
    pub seen: Arc<Mutex<Vec<Seen>>>,
    pub exchanges: Arc<Mutex<Vec<HashMap<String, String>>>>,
}

impl FakeWorld {
    /// Loamz Data as a server is given it.
    pub fn loamz_data(&self) -> LoamzData {
        let exchange = Exchange {
            endpoint: format!("{}/protocol/openid-connect/token", self.sign_in),
            client_id: "loamz-agents".into(),
            client_secret: "s3cret".into(),
        };
        LoamzData::new(Data::new(&self.data, "loamz-data", exchange).expect("a client"))
    }
}

pub async fn fake_world() -> FakeWorld {
    let world = FakeWorld::default();
    let (seen, forms) = (world.seen.clone(), world.exchanges.clone());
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
                if headers.get("authorization").and_then(|v| v.to_str().ok()) == Some(format!("Bearer {PRINCIPAL}").as_str()) && ws == "w1" {
                    return (StatusCode::OK, Json(json!({"id": ws, "role": "user"})));
                }
                let token = headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer dt:")).unwrap_or_default().to_owned();
                match spaces_of(&subject_of(&token)).as_array().and_then(|a| a.iter().find(|w| w["id"] == ws.as_str()).cloned()) {
                    Some(w) => (StatusCode::OK, Json(json!({"id": ws, "role": acting_role(&w["role"]), "person_admin": w["role"] == "admin"}))),
                    None => (StatusCode::NOT_FOUND, Json(json!({"detail": "not found"}))),
                }
            }),
        )
        .route(
            "/api/v1/workspaces/{ws}/events",
            get(|UrlState(d): UrlState<FakeData>, UrlPath(ws): UrlPath<String>, axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>, headers: HeaderMap| async move {
                note(&d, "/events", &headers);
                if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(format!("Bearer {PRINCIPAL}").as_str()) || ws != "w1" {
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
                    return (StatusCode::NOT_FOUND, Json(json!({"detail": "secret.main.x was not found, or you may not read it"})));
                }
                (StatusCode::OK, Json(json!({"id": "r1", "state": "succeeded", "result": {"columns": [{"name": "n", "type": "bigint"}], "rows": [[42]], "truncated": false}})))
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
    FakeWorld {
        sign_in: listen(keycloak).await,
        data: listen(api).await,
        ..world
    }
}
