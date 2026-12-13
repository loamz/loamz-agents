//! One error type for the whole server, answered as an RFC 9457 `application/problem+json` document in one place.

use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("sign in required")]
    Unauthorized,
    /// Missing and forbidden are one answer: nothing is revealed about what exists.
    #[error("not found")]
    NotFound,
    #[error("{0}")]
    Conflict(String),
    /// Known, and refused for now: a deployment that is switched off.
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    Unavailable(String),
    /// What the workspace may spend is spent.
    #[error("{0}")]
    Exhausted(String),
    /// Something failed that the caller cannot fix; the cause is logged, never shown.
    #[error("the server could not do that")]
    Internal,
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<loamz_agents_stores::DbError> for Error {
    fn from(e: loamz_agents_stores::DbError) -> Self {
        tracing::error!(error = %e, "database");
        Self::Internal
    }
}

impl From<loamz_agents_runtime::TaskError> for Error {
    fn from(e: loamz_agents_runtime::TaskError) -> Self {
        tracing::error!(error = %e, "tasks");
        Self::Internal
    }
}

/// What an outside system said, told to the person as it is.
impl From<loamz_agents_integration::Error> for Error {
    fn from(error: loamz_agents_integration::Error) -> Self {
        use loamz_agents_integration::Error as Outside;
        match error {
            Outside::NotFound => Self::NotFound,
            Outside::Invalid(why) => Self::Invalid(why),
            Outside::SignedOut => Self::Unauthorized,
            Outside::Unavailable(why) => Self::Unavailable(why),
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Invalid(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            Self::Exhausted(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        };
        // A spent budget will not pass in seconds, so it has its own type and clients do not retry it; the rest say it all by status.
        let kind = match self {
            Self::Exhausted(_) => "https://loamz.com/problems/quota-exceeded",
            _ => "about:blank",
        };
        let body = json!({
            "type": kind,
            "title": status.canonical_reason().unwrap_or("Error"),
            "status": status.as_u16(),
            "detail": self.to_string(),
        });
        let mut response = (status, Json(body)).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/problem+json"),
        );
        response
    }
}
