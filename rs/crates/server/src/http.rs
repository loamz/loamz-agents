//! The edge: a route table that also remembers every path it serves (a test holds it to the `OpenAPI` document), and the problem document.

use axum::{
    Router,
    handler::Handler,
    routing::{delete, get, patch, post, put},
};
use utoipa::{
    ToSchema,
    openapi::{ContentBuilder, Ref, RefOr, Response, ResponseBuilder},
};

use crate::state::Shared;

/// An RFC 9457 problem document: how every refusal and failure is answered.
#[derive(serde::Serialize, ToSchema)]
pub struct Problem {
    /// A URI naming the kind of problem (`about:blank` when the status says it all).
    pub r#type: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
}

/// The 401 that every endpoint behind sign-in can answer. Name it in `responses(...)` instead of writing it out each time.
pub struct Unauthorized;

impl utoipa::IntoResponses for Unauthorized {
    fn responses() -> std::collections::BTreeMap<String, RefOr<Response>> {
        let problem = ContentBuilder::new()
            .schema(Some(Ref::from_schema_name("Problem")))
            .build();
        let response = ResponseBuilder::new()
            .description("No valid token.")
            .content("application/problem+json", problem)
            .build();
        [("401".to_owned(), RefOr::T(response))].into()
    }
}

/// Raw bytes in a request or answer (a file, a recording, speech): described as a binary string, so generated clients send and
/// receive bytes, not a list of numbers. Only the `OpenAPI` document uses it.
#[derive(ToSchema)]
#[schema(value_type = String, format = Binary)]
pub struct Binary(#[allow(dead_code)] Vec<u8>);

#[derive(Default)]
pub struct Routes {
    router: Router<Shared>,
    seen: Vec<(&'static str, String)>,
}

impl Routes {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn get<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, get(h));
        self.seen.push(("GET", path.to_owned()));
        self
    }

    #[must_use]
    pub fn post<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, post(h));
        self.seen.push(("POST", path.to_owned()));
        self
    }

    #[must_use]
    pub fn put<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, put(h));
        self.seen.push(("PUT", path.to_owned()));
        self
    }

    #[must_use]
    pub fn patch<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, patch(h));
        self.seen.push(("PATCH", path.to_owned()));
        self
    }

    #[must_use]
    pub fn delete<H: Handler<T, Shared>, T: 'static>(mut self, path: &str, h: H) -> Self {
        self.router = self.router.route(path, delete(h));
        self.seen.push(("DELETE", path.to_owned()));
        self
    }

    #[must_use]
    pub fn merge(mut self, other: Self) -> Self {
        self.router = self.router.merge(other.router);
        self.seen.extend(other.seen);
        self
    }

    pub fn into_parts(self) -> (Router<Shared>, Vec<(&'static str, String)>) {
        (self.router, self.seen)
    }
}
