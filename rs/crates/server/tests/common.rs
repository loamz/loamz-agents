//! A server in the test's own process: a real router, a real SQLite database, tokens signed with a key the server is given, and a model
//! written for the test (the kernel's `Model` trait is the seam; the real vendor is tried by the provider crate's ignored test).
#![allow(clippy::expect_used, clippy::must_use_candidate, clippy::doc_markdown)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use http_body_util::BodyExt;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use loamz_agents_kernel::{Limits, Model, ModelEvent, ModelRequest, Usage, model::ModelStream};
use loamz_agents_server::{auth::Verifier, router, state::App};
use loamz_agents_stores::{Db, Threads};
use rsa::{RsaPrivateKey, pkcs1::EncodeRsaPrivateKey, traits::PublicKeyParts};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tower::ServiceExt;

pub const ISSUER: &str = "http://keycloak.test/realms/loamz";
pub const AUDIENCE: &str = "loamz-agents";

struct Keys {
    good_pem: String,
    other_pem: String,
    jwks: String,
}

fn keys() -> &'static Keys {
    static KEYS: OnceLock<Keys> = OnceLock::new();
    KEYS.get_or_init(|| {
        let mut rng = rand::thread_rng();
        let good = RsaPrivateKey::new(&mut rng, 2048).expect("key");
        let other = RsaPrivateKey::new(&mut rng, 2048).expect("key");
        let jwks = json!({"keys": [{
            "kty": "RSA", "kid": "k1", "use": "sig", "alg": "RS256",
            "n": URL_SAFE_NO_PAD.encode(good.n().to_bytes_be()),
            "e": URL_SAFE_NO_PAD.encode(good.e().to_bytes_be()),
        }]});
        Keys {
            good_pem: good
                .to_pkcs1_pem(rsa::pkcs8::LineEnding::LF)
                .expect("pem")
                .to_string(),
            other_pem: other
                .to_pkcs1_pem(rsa::pkcs8::LineEnding::LF)
                .expect("pem")
                .to_string(),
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

/// A model that says how many messages it was given, or waits to be let go.
pub struct Scripted {
    pub gate: Option<Arc<Notify>>,
}

impl Model for Scripted {
    #[allow(clippy::unnecessary_literal_bound)]
    fn name(&self) -> &str {
        "scripted"
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let gate = self.gate.clone();
        let said = format!("{} messages", request.messages.len());
        Box::pin(async_stream_like(gate, said))
    }
}

fn async_stream_like(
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
                    })),
                    3,
                )),
                _ => None,
            }
        }
    })
}

pub struct Server {
    pub router: Router,
}

pub async fn server(gate: Option<Arc<Notify>>) -> Server {
    let dir = std::env::temp_dir().join(format!("loamz-agents-api-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let file = dir.join(format!(
        "{:x}.db",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos()
    ));
    let db = Db::connect(&format!("sqlite:{}?mode=rwc", file.display()))
        .await
        .expect("db");
    let verifier = Verifier::new(ISSUER, AUDIENCE);
    verifier.set_keys(&keys().jwks).expect("keys");
    let app = Arc::new(App {
        threads: Threads::new(db),
        model: Arc::new(Scripted { gate }),
        verifier,
        limits: Limits {
            timeout: Duration::from_secs(20),
            ..Limits::default()
        },
        running: Mutex::new(HashMap::new()),
    });
    Server {
        router: router(app),
    }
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
        let response = self.router.clone().oneshot(req).await.expect("response");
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
