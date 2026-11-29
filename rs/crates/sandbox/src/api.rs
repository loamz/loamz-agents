//! HTTP contract for the standalone interpreter.

use std::{path::Path, sync::Arc};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path as RoutePath, Request, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use utoipa::{
    Modify, OpenApi, ToSchema,
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
};

use crate::{
    Error, ExecRequest, ExecResult, Health, OpenSession, Session, model::BODY_LIMIT,
    service::Service,
};

pub struct Token(String);

impl Token {
    pub fn from_file(path: &Path) -> std::io::Result<Self> {
        use std::io::Read;
        let mut raw = String::new();
        std::fs::File::open(path)?
            .take(1025)
            .read_to_string(&mut raw)?;
        let value = raw.trim_end_matches(['\r', '\n']);
        if raw.len() > 1024
            || value.len() < 32
            || !value.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(b, b'-' | b'.' | b'_' | b'~' | b'+' | b'/' | b'=')
            })
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid sandbox bearer token file",
            ));
        }
        raw.truncate(value.len());
        Ok(Self(raw))
    }

    pub(crate) fn value(&self) -> &str {
        &self.0
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = SandboxProblem)]
struct Problem {
    r#type: &'static str,
    title: &'static str,
    status: u16,
    detail: String,
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Invalid => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Conflict => StatusCode::CONFLICT,
            Self::Gone => StatusCode::GONE,
            Self::Method => StatusCode::METHOD_NOT_ALLOWED,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::AtCapacity => StatusCode::TOO_MANY_REQUESTS,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
        };
        let problem = Problem {
            r#type: "about:blank",
            title: status.canonical_reason().unwrap_or("Sandbox error"),
            status: status.as_u16(),
            detail: self.to_string(),
        };
        let mut response = (status, Json(problem)).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/problem+json"),
        );
        if self == Self::Unauthorized {
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                header::HeaderValue::from_static("Bearer"),
            );
        }
        response
    }
}

impl Error {
    pub(crate) fn from_status(status: StatusCode) -> Self {
        match status {
            StatusCode::BAD_REQUEST => Self::Invalid,
            StatusCode::UNAUTHORIZED => Self::Unauthorized,
            StatusCode::NOT_FOUND => Self::NotFound,
            StatusCode::CONFLICT => Self::Conflict,
            StatusCode::GONE => Self::Gone,
            StatusCode::METHOD_NOT_ALLOWED => Self::Method,
            StatusCode::PAYLOAD_TOO_LARGE => Self::TooLarge,
            StatusCode::TOO_MANY_REQUESTS => Self::AtCapacity,
            StatusCode::GATEWAY_TIMEOUT => Self::Timeout,
            _ => Self::Unavailable,
        }
    }
}

struct Auth([u8; 32]);

impl Auth {
    fn new(token: &Token) -> Self {
        Self(Sha256::digest(token.value().as_bytes()).into())
    }

    fn allows(&self, headers: &HeaderMap) -> bool {
        let mut values = headers.get_all(header::AUTHORIZATION).iter();
        let value = values.next().and_then(|value| value.to_str().ok());
        if values.next().is_some() {
            return false;
        }
        value
            .and_then(|value| value.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
            .is_some_and(|(_, token)| {
                let input: [u8; 32] = Sha256::digest(token.as_bytes()).into();
                bool::from(self.0.ct_eq(&input))
            })
    }
}

async fn authorize(State(auth): State<Arc<Auth>>, request: Request, next: Next) -> Response {
    if auth.allows(request.headers()) {
        let mut response = next.run(request).await;
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-store"),
        );
        response
    } else {
        Error::Unauthorized.into_response()
    }
}

pub fn router(service: Service, token: &Token) -> Router {
    Router::new()
        .route("/healthz", get(health))
        .route("/v1/sessions", post(open))
        .route("/v1/sessions/{id}/exec", post(exec))
        .route("/v1/sessions/{id}", delete(close))
        .fallback(|| async { Error::NotFound })
        .method_not_allowed_fallback(|| async { Error::Method })
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(middleware::from_fn_with_state(
            Arc::new(Auth::new(token)),
            authorize,
        ))
        .with_state(service)
}

fn payload<T>(body: Result<Json<T>, JsonRejection>) -> Result<T, Error> {
    body.map(|Json(value)| value).map_err(|error| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Error::TooLarge
        } else {
            Error::Invalid
        }
    })
}

fn session_id(
    id: Result<RoutePath<String>, axum::extract::rejection::PathRejection>,
) -> Result<String, Error> {
    id.map(|RoutePath(id)| id).map_err(|_| Error::Invalid)
}

#[utoipa::path(get, path = "/healthz", tag = "sandbox", operation_id = "sandboxHealth",
    responses(
        (status = 200, description = "Service is ready", body = Health),
        (status = 401, description = "Missing or invalid bearer", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Runtime unavailable", body = Problem, content_type = "application/problem+json")
    ))]
async fn health(State(service): State<Service>) -> Result<Json<Health>, Error> {
    if !service.available() {
        return Err(Error::Unavailable);
    }
    Ok(Json(Health {
        status: "ok".into(),
    }))
}

#[utoipa::path(post, path = "/v1/sessions", tag = "sandbox", operation_id = "openSession",
    request_body = OpenSession,
    responses(
        (status = 201, description = "Session opened, or the same session already exists", body = Session),
        (status = 400, description = "Invalid id, mount or request", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or invalid bearer", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Id already open with different mounts", body = Problem, content_type = "application/problem+json"),
        (status = 410, description = "Session stopped and must be closed", body = Problem, content_type = "application/problem+json"),
        (status = 413, description = "Request too large", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "Session cap reached", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Runtime unavailable", body = Problem, content_type = "application/problem+json")
    ))]
async fn open(
    State(service): State<Service>,
    body: Result<Json<OpenSession>, JsonRejection>,
) -> Result<(StatusCode, Json<Session>), Error> {
    let session = service.open(payload(body)?).await?;
    Ok((StatusCode::CREATED, Json(session)))
}

#[utoipa::path(post, path = "/v1/sessions/{id}/exec", tag = "sandbox", operation_id = "executeInSession",
    params(("id" = String, Path, description = "Caller-assigned session id")),
    request_body = ExecRequest,
    responses(
        (status = 200, description = "Python execution result", body = ExecResult),
        (status = 400, description = "Invalid id or request", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or invalid bearer", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Session missing or expired", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Session busy", body = Problem, content_type = "application/problem+json"),
        (status = 410, description = "Python stopped; close the session before reopening", body = Problem, content_type = "application/problem+json"),
        (status = 413, description = "Request or code too large", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Runtime unavailable", body = Problem, content_type = "application/problem+json"),
        (status = 504, description = "Deadline expired and session stopped", body = Problem, content_type = "application/problem+json")
    ))]
async fn exec(
    State(service): State<Service>,
    id: Result<RoutePath<String>, axum::extract::rejection::PathRejection>,
    body: Result<Json<ExecRequest>, JsonRejection>,
) -> Result<Json<ExecResult>, Error> {
    Ok(Json(service.exec(&session_id(id)?, payload(body)?).await?))
}

#[utoipa::path(delete, path = "/v1/sessions/{id}", tag = "sandbox", operation_id = "closeSession",
    params(("id" = String, Path, description = "Caller-assigned session id")),
    responses(
        (status = 204, description = "Session closed"),
        (status = 400, description = "Invalid id", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Missing or invalid bearer", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Session missing or expired", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Session busy", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Runtime unavailable", body = Problem, content_type = "application/problem+json")
    ))]
async fn close(
    State(service): State<Service>,
    id: Result<RoutePath<String>, axum::extract::rejection::PathRejection>,
) -> Result<StatusCode, Error> {
    service.close(&session_id(id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

struct Bearer;

impl Modify for Bearer {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = api.components.as_mut() {
            components.add_security_scheme(
                "sandboxBearer",
                SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build()),
            );
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(title = "Loamz Sandbox", version = "1.0.0"),
    paths(health, open, exec, close),
    components(schemas(Health, OpenSession, crate::Mount, Session, ExecRequest, ExecResult, crate::FileChange, Problem)),
    security(("sandboxBearer" = [])),
    modifiers(&Bearer),
    tags((name = "sandbox", description = "Stateful Python sessions in gVisor"))
)]
struct Api;

pub const COMMITTED: &str = include_str!("../../../../specs/sandbox/v1/openapi.yaml");

pub fn yaml() -> Result<String, String> {
    Api::openapi().to_yaml().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_bearer_values_and_rejects_ambiguous_headers() {
        let token = Token("a".repeat(32));
        let auth = Auth::new(&token);
        let mut headers = HeaderMap::new();
        assert!(!auth.allows(&headers));
        headers.insert(
            header::AUTHORIZATION,
            header::HeaderValue::from_static("Bearer wrong"),
        );
        assert!(!auth.allows(&headers));
        headers.insert(
            header::AUTHORIZATION,
            header::HeaderValue::from_static("bearer aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        );
        assert!(auth.allows(&headers));
        headers.append(
            header::AUTHORIZATION,
            header::HeaderValue::from_static("Bearer other"),
        );
        assert!(!auth.allows(&headers));
    }
}
