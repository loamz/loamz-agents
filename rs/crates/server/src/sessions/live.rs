//! What happens in a conversation, as it happens: one stream for as long as it is open, whoever or whatever made the agent work.

use std::{convert::Infallible, time::SystemTime};

use axum::{
    extract::{Path, Query, State},
    http::request::Parts,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use loamz_agents_runtime::{Seen, Watch, saved_id};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{
    SessionPath,
    access::{Need, reachable},
    elsewhere::elsewhere,
};
use crate::{
    error::Result,
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

/// One event of the stream. An answer is `run.started`, then any number of `message.delta`, `tool.started` and `tool.finished`, and one of
/// `run.completed`, `run.waiting` and `run.failed`.
#[derive(Serialize, ToSchema)]
#[serde(tag = "type")]
#[allow(dead_code)]
pub(super) enum StreamEvent {
    /// The agent has read a message: it is now part of the conversation, behind everything that was said before.
    #[serde(rename = "message.taken")]
    MessageTaken {
        id: String,
        /// `message`, `schedule`, `timer` or `event`.
        cause: String,
        text: String,
        files: Vec<String>,
        created_ms: i64,
    },
    #[serde(rename = "run.started")]
    RunStarted { run_id: String, model: String },
    #[serde(rename = "message.delta")]
    MessageDelta { text: String },
    /// Another server goes on with the answer, from what was saved: forget what came since `run.started` and read the conversation again.
    #[serde(rename = "message.reset")]
    MessageReset {},
    #[serde(rename = "tool.started")]
    ToolStarted {
        id: String,
        name: String,
        arguments: serde_json::Value,
    },
    #[serde(rename = "tool.finished")]
    ToolFinished {
        id: String,
        name: String,
        ok: bool,
        output: String,
    },
    #[serde(rename = "run.completed")]
    RunCompleted {
        text: String,
        input_tokens: u64,
        /// The part of the input that the model provider still had from an earlier request.
        cached_tokens: u64,
        output_tokens: u64,
    },
    /// The person has to decide something; the conversation says what.
    #[serde(rename = "run.waiting")]
    RunWaiting {},
    #[serde(rename = "run.failed")]
    RunFailed { reason: String },
    /// Some events are gone: read the conversation again. The stream goes on behind them.
    #[serde(rename = "session.changed")]
    SessionChanged {},
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct After {
    /// Only events after this number: the `live` of the conversation as it was read, or the `id` of the last event seen. Left out, only
    /// what happens from now on.
    after: Option<i64>,
}

fn events(
    app: Shared,
    mut watch: Watch,
    until: SystemTime,
) -> impl futures_util::Stream<Item = std::result::Result<Event, Infallible>> {
    async_stream::stream! {
        // A stream does not outlive the sign-in it was opened with; the client comes back with a new one.
        let left = until.duration_since(SystemTime::now()).unwrap_or_default();
        let over = tokio::time::sleep(left);
        tokio::pin!(over);
        loop {
            let seen = tokio::select! {
                seen = watch.next() => seen,
                () = app.runtime.closed() => break,
                () = &mut over => break,
            };
            match seen {
                Seen::Parts(parts) => for part in parts {
                    yield Ok(Event::default().id(part.id.to_string()).event(part.kind).data(&*part.data));
                },
                Seen::Behind => {
                    yield Ok(Event::default().id(watch.seen().to_string()).event("session.changed").data(r#"{"type":"session.changed"}"#));
                }
            }
        }
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/sessions/{id}/live", operation_id = "sessions_live", tag = "sessions", params(SessionPath, After),
    summary = "What happens in a conversation, as it happens.",
    description = "Server-sent events (see StreamEvent) for as long as the client listens: open it once with the conversation, and the answers to every message come on it. Each event has an `id`; a client that was cut off goes on with `after` or the `Last-Event-ID` header. It ends when the sign-in it was opened with ends: open it again with a new one.",
    responses(
        (status = 200, description = "The stream.", body = StreamEvent, content_type = "text/event-stream"),
        Unauthorized,
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn live(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    Query(q): Query<After>,
    parts: Parts,
) -> Result<Response> {
    let reached = reachable(&app, &m, &id, Need::Read).await?;
    // An always-on agent works with nobody's sign-in, so it has no server of its own to pass the request on to.
    let person_bound = reached.always_on.is_none();
    if person_bound
        && let Some(there) = elsewhere(&app, &m, &id, &parts, axum::body::Bytes::new()).await?
    {
        return Ok(there);
    }
    let last = parts.headers.get("last-event-id");
    let last = last.and_then(|v| v.to_str().ok()?.parse().ok());
    // In this order nothing falls between what was saved and what comes.
    let live = app.lives.of(&id);
    let position = app.sessions.position(&id).await?;
    live.at(position, 0);
    let watch = live.watch(last.or(q.after).unwrap_or_else(|| saved_id(position)));
    let stream = events(app, watch, m.caller.expires);
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}

pub(super) fn routes() -> Routes {
    Routes::new().get("/api/v1/workspaces/{ws}/sessions/{id}/live", live)
}

#[derive(utoipa::OpenApi)]
#[openapi(paths(live), components(schemas(StreamEvent)))]
pub(super) struct Doc;
