//! The web console, served by this server: the built files of `web/`, and the few settings it needs at run time, so one image
//! works under any address. One origin for pages and API, so no cross-origin rules are needed.

use std::path::{Path, PathBuf};

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use tower_http::services::ServeDir;

/// What the console is told. All of it is public: the sign-in provider, its client there, who may frame it, and which sign-in choices
/// get a button of their own.
#[derive(Clone, Debug, Serialize)]
pub struct Settings {
    pub authority: String,
    pub client_id: String,
    /// Origins that may frame the console and hand it a token. `*` stands for one whole name.
    pub frame_origins: Vec<String>,
    /// Identity providers of the sign-in service, such as `google`, that the console offers as buttons of their own.
    pub sign_in_providers: Vec<String>,
}

/// A provider's name is short and plain, as Keycloak's aliases are: it goes into the sign-in address.
#[must_use]
pub fn is_provider(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

/// A frame origin is `http(s)://host[:port]`, where the host may start with `*.`. Anything else could write into a header.
#[must_use]
pub fn is_origin(origin: &str) -> bool {
    let Some(rest) = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
    else {
        return false;
    };
    let rest = rest.strip_prefix("*.").unwrap_or(rest);
    !rest.is_empty()
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
}

/// Why the console could not be set up.
#[derive(Debug, thiserror::Error)]
pub enum ConsoleError {
    #[error("the sign-in provider's address: {0}")]
    Authority(String),
    #[error("{0} is not an origin such as https://data.example.com")]
    NotAnOrigin(String),
    #[error("{0} is not the name of a sign-in provider such as google")]
    NotAProvider(String),
    #[error("the content policy is not a valid header")]
    Policy,
    #[error("{} has no index.html: build the console first", .0.display())]
    NoIndex(PathBuf),
}

/// Pages load only from here, and talk only to here and to the sign-in provider. No inline scripts.
fn policy(settings: &Settings) -> Result<HeaderValue, ConsoleError> {
    let provider = reqwest::Url::parse(&settings.authority)
        .map_err(|e| ConsoleError::Authority(e.to_string()))?
        .origin()
        .ascii_serialization();
    if let Some(bad) = settings.frame_origins.iter().find(|o| !is_origin(o)) {
        return Err(ConsoleError::NotAnOrigin(bad.clone()));
    }
    if let Some(bad) = settings.sign_in_providers.iter().find(|p| !is_provider(p)) {
        return Err(ConsoleError::NotAProvider(bad.clone()));
    }
    let framed_by = settings.frame_origins.join(" ");
    HeaderValue::from_str(&format!(
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; \
         font-src 'self' data:; connect-src 'self' {provider}; object-src 'none'; base-uri 'none'; frame-ancestors 'self' {framed_by}"
    ))
    .map_err(|_| ConsoleError::Policy)
}

/// True when the last path segment has a file extension (e.g. `/assets/app.js`).
fn has_extension(path: &str) -> bool {
    let last = path.rsplit('/').next().unwrap_or("");
    !last.is_empty() && last.contains('.')
}

async fn guard(State(policy): State<HeaderValue>, request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    response
}

/// Adds the console to the API's router: `/config.json` always, and the pages when there is a folder of them.
pub fn mount(
    api: Router,
    settings: Settings,
    folder: Option<&Path>,
) -> Result<Router, ConsoleError> {
    let policy = policy(&settings)?;
    let mut console = Router::new().route(
        "/config.json",
        get(move || {
            let settings = settings.clone();
            async move { Json(settings) }
        }),
    );
    if let Some(folder) = folder {
        let index = folder.join("index.html");
        if !index.is_file() {
            return Err(ConsoleError::NoIndex(folder.to_owned()));
        }
        let spa = move |State(index): State<PathBuf>, request: Request, next: Next| async move {
            let path = request.uri().path().to_owned();
            let res = next.run(request).await;
            let traversal = path.contains("..") || path.to_ascii_lowercase().contains("%2e");
            // A missing API route stays a 404: a client must never read the console's page as an answer.
            let api = path == "/api" || path.starts_with("/api/");
            if res.status() == StatusCode::NOT_FOUND
                && !api
                && !traversal
                && !has_extension(&path)
                && let Ok(bytes) = tokio::fs::read(&index).await
            {
                return (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    bytes,
                )
                    .into_response();
            }
            res
        };
        console = console.fallback_service(
            Router::new()
                .fallback_service(ServeDir::new(folder))
                .layer(middleware::from_fn_with_state(index, spa)),
        );
    }
    Ok(api.merge(console.layer(middleware::from_fn_with_state(policy, guard))))
}
