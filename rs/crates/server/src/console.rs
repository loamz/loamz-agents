//! The web console, served by this server: the static export of `web/`, and the few settings it needs at run time, so one image
//! works under any address. One origin for pages and API, so no cross-origin rules are needed.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderName, HeaderValue, Uri, header},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use serde::Serialize;
use tower_http::services::{ServeDir, ServeFile};

/// What the console is told. All of it is public: the sign-in provider, its client there, and who may frame it.
#[derive(Clone, Debug, Serialize)]
pub struct Settings {
    pub authority: String,
    pub client_id: String,
    /// Origins that may frame the console and hand it a token. `*` stands for one whole name.
    pub frame_origins: Vec<String>,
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
    #[error("the content policy is not a valid header")]
    Policy,
    #[error("{}: {source}", folder.display())]
    Pages {
        folder: PathBuf,
        source: std::io::Error,
    },
    #[error("{} has no index.html: build the console first", .0.display())]
    NoIndex(PathBuf),
}

/// Pages load only from here, and talk only to here and to the sign-in provider. The static export carries its own inline scripts.
fn policy(settings: &Settings) -> Result<HeaderValue, ConsoleError> {
    let provider = reqwest::Url::parse(&settings.authority)
        .map_err(|e| ConsoleError::Authority(e.to_string()))?
        .origin()
        .ascii_serialization();
    if let Some(bad) = settings.frame_origins.iter().find(|o| !is_origin(o)) {
        return Err(ConsoleError::NotAnOrigin(bad.clone()));
    }
    let framed_by = settings.frame_origins.join(" ");
    HeaderValue::from_str(&format!(
        "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; \
         font-src 'self' data:; connect-src 'self' {provider}; object-src 'none'; base-uri 'none'; frame-ancestors 'self' {framed_by}"
    ))
    .map_err(|_| ConsoleError::Policy)
}

/// Every page of the export by the path a person asks for: `/chat` and `/chat/` are `chat.html`.
fn pages(root: &Path) -> std::io::Result<HashMap<String, Uri>> {
    let mut found = HashMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(root.join(&folder))? {
            let entry = entry?;
            let relative = folder.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                pending.push(relative);
                continue;
            }
            let Some(file) = relative.to_str() else {
                continue;
            };
            let Some(page) = file.strip_suffix(".html") else {
                continue;
            };
            let Ok(target) = Uri::try_from(format!("/{file}")) else {
                continue;
            };
            let page = if page == "index" { "" } else { page };
            found.insert(format!("/{page}"), target.clone());
            found.insert(format!("/{page}/"), target);
        }
    }
    Ok(found)
}

async fn page(State(pages): State<Arc<HashMap<String, Uri>>>, mut request: Request) -> Request {
    if let Some(target) = pages.get(request.uri().path()) {
        let mut parts = target.clone().into_parts();
        parts.path_and_query = match request.uri().query() {
            Some(query) => format!("{}?{query}", target.path()).parse().ok(),
            None => parts.path_and_query,
        };
        if let Ok(uri) = Uri::from_parts(parts) {
            *request.uri_mut() = uri;
        }
    }
    request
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
        let found = pages(folder).map_err(|source| ConsoleError::Pages {
            folder: folder.to_owned(),
            source,
        })?;
        if !found.contains_key("/") {
            return Err(ConsoleError::NoIndex(folder.to_owned()));
        }
        let files =
            ServeDir::new(folder).not_found_service(ServeFile::new(folder.join("404.html")));
        console = console.fallback_service(
            Router::new()
                .fallback_service(files)
                .layer(middleware::map_request_with_state(Arc::new(found), page)),
        );
    }
    Ok(api.merge(console.layer(middleware::from_fn_with_state(policy, guard))))
}
