//! With several servers, a conversation is worked on at one of them: that is where the person's sign-in is, and where the text is while it
//! is being written. A request that comes in at another one is passed on to it, with the same sign-in.

use std::time::Duration;

use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, HeaderName, header, request::Parts},
    response::Response,
};

use super::SessionRow;
use crate::{
    error::{Error, Result},
    member::Member,
    state::Shared,
};

/// Says that a request was passed on, so it is not passed on again.
const PASSED: HeaderName = HeaderName::from_static("loamz-passed-on");
const KEEP: [HeaderName; 4] = [
    header::AUTHORIZATION,
    header::CONTENT_TYPE,
    header::ACCEPT,
    HeaderName::from_static("last-event-id"),
];

/// How the servers reach each other.
pub struct Peers(reqwest::Client);

impl Default for Peers {
    fn default() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build();
        Self(client.unwrap_or_default())
    }
}

impl Peers {
    async fn pass(
        &self,
        address: &str,
        parts: &Parts,
        body: Bytes,
    ) -> std::result::Result<Response, reqwest::Error> {
        let path = parts.uri.path_and_query().map_or("/", |p| p.as_str());
        let mut headers = HeaderMap::new();
        headers.insert(PASSED, header::HeaderValue::from_static("1"));
        for name in KEEP {
            if let Some(value) = parts.headers.get(&name) {
                headers.insert(name, value.clone());
            }
        }
        let mut answer = self
            .0
            .request(
                parts.method.clone(),
                format!("{}{path}", address.trim_end_matches('/')),
            )
            .headers(headers)
            .body(body)
            .send()
            .await?;
        let mut response = Response::new(Body::empty());
        *response.status_mut() = answer.status();
        if let Some(kind) = answer.headers().get(header::CONTENT_TYPE) {
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, kind.clone());
        }
        // Piece by piece, as it comes: a stream goes on for as long as both ends want it.
        *response.body_mut() = Body::from_stream(async_stream::stream! {
            while let Some(piece) = answer.chunk().await.transpose() {
                let broken = piece.is_err();
                yield piece;
                if broken {
                    break;
                }
            }
        });
        Ok(response)
    }
}

/// The answer of the server where the conversation is worked on, or nothing when that is this one. A server that cannot be reached loses
/// it to this one.
pub(crate) async fn elsewhere(
    app: &Shared,
    m: &Member,
    session: &str,
    parts: &Parts,
    body: Bytes,
) -> Result<Option<Response>> {
    let (person, here) = (&m.caller.subject, app.runtime.server());
    let passed = parts.headers.contains_key(PASSED);
    let home = app.sessions.home(session, person, here, passed).await?;
    if let Some(address) = home {
        match app.peers.pass(&address, parts, body).await {
            Ok(response) => return Ok(Some(response)),
            Err(error) => {
                tracing::warn!(%error, %address, "another server cannot be reached; its conversation goes on here");
                app.sessions.home(session, person, here, true).await?;
            }
        }
    }
    app.sign_ins.keep(&m.caller);
    Ok(None)
}

/// The conversation, if it is the person's.
pub(super) async fn own(app: &Shared, m: &Member, session: &str) -> Result<SessionRow> {
    app.sessions
        .chat(&m.ws, &m.caller.subject, session)
        .await?
        .ok_or(Error::NotFound)
}
