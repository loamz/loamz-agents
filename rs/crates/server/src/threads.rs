//! Conversations: make a thread, read it, and send a message (the answer streams back as server-sent events).

use std::convert::Infallible;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
};
use futures_util::{Stream, StreamExt, pin_mut};
use loamz_agents_kernel::{RunEvent, run};
use loamz_agents_stores::{Busy, Finished, StoredMessage, Thread};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    auth::Caller,
    error::{Error, Result},
    http::{Problem, Routes},
    state::Shared,
};

const MAX_TEXT: usize = 100_000;
const MAX_TITLE: usize = 200;

/// A workspace of Loamz Data. The person's own threads in it are all they see.
#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct ThreadPath {
    ws: String,
    /// The thread's id.
    id: String,
}

/// A conversation with an agent.
#[derive(Serialize, ToSchema)]
struct ThreadView {
    id: String,
    /// What was first said in it, until it is renamed.
    title: String,
    created_ms: i64,
    updated_ms: i64,
}

fn thread_view(t: Thread) -> ThreadView {
    ThreadView {
        id: t.id,
        title: t.title,
        created_ms: t.created_ms,
        updated_ms: t.updated_ms,
    }
}

#[derive(Serialize, ToSchema)]
struct ThreadList {
    /// The person's threads in the workspace, the one touched last first.
    items: Vec<ThreadView>,
}

/// One thing said in a thread.
#[derive(Serialize, ToSchema)]
struct MessageView {
    id: String,
    /// `user` or `assistant`.
    role: String,
    text: String,
    created_ms: i64,
}

fn message_view(m: StoredMessage) -> MessageView {
    MessageView {
        id: m.id,
        role: m.role.as_str().to_owned(),
        text: m.text,
        created_ms: m.created_ms,
    }
}

/// A thread and everything said in it.
#[derive(Serialize, ToSchema)]
struct ThreadDetail {
    id: String,
    title: String,
    created_ms: i64,
    updated_ms: i64,
    messages: Vec<MessageView>,
}

/// What to make a thread with. Both are optional.
#[derive(Deserialize, ToSchema)]
struct NewThread {
    /// Left out, the thread is titled by what is first said in it.
    title: Option<String>,
}

/// What the person says.
#[derive(Deserialize, ToSchema)]
struct NewMessage {
    text: String,
}

/// One event of a stream, in the order sent: `run.started`, any number of `message.delta`, then one of `run.completed` and `run.failed`.
#[derive(Serialize, ToSchema)]
#[serde(tag = "type")]
#[allow(dead_code)]
enum StreamEvent {
    #[serde(rename = "run.started")]
    RunStarted { run_id: String, model: String },
    #[serde(rename = "message.delta")]
    MessageDelta { text: String },
    #[serde(rename = "run.completed")]
    RunCompleted {
        text: String,
        input_tokens: u64,
        output_tokens: u64,
    },
    #[serde(rename = "run.failed")]
    RunFailed { reason: String },
}

fn workspace(ws: &str) -> Result<()> {
    if ws.is_empty() || ws.len() > 128 {
        return Err(Error::NotFound);
    }
    Ok(())
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/threads", operation_id = "threads_create", tag = "threads", params(WorkspacePath), request_body(content = NewThread, description = "Optional."),
    summary = "Start a conversation.",
    responses((status = 201, description = "The new, empty thread.", body = ThreadView), (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"))
)]
async fn create(
    State(app): State<Shared>,
    caller: Caller,
    Path(ws): Path<String>,
    body: Bytes,
) -> Result<(StatusCode, Json<ThreadView>)> {
    workspace(&ws)?;
    let title = if body.is_empty() {
        None
    } else {
        parse::<NewThread>(&body)?.title
    };
    let title = title.unwrap_or_default();
    if title.chars().count() > MAX_TITLE {
        return Err(Error::Invalid(format!(
            "a title is at most {MAX_TITLE} characters"
        )));
    }
    let t = app.threads.create(&ws, &caller.subject, &title).await?;
    Ok((StatusCode::CREATED, Json(thread_view(t))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/threads", operation_id = "threads_list", tag = "threads", params(WorkspacePath),
    summary = "The person's conversations in the workspace.",
    responses((status = 200, description = "The threads.", body = ThreadList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(
    State(app): State<Shared>,
    caller: Caller,
    Path(ws): Path<String>,
) -> Result<Json<ThreadList>> {
    workspace(&ws)?;
    let items = app
        .threads
        .list(&ws, &caller.subject)
        .await?
        .into_iter()
        .map(thread_view)
        .collect();
    Ok(Json(ThreadList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/threads/{id}", operation_id = "threads_get", tag = "threads", params(ThreadPath),
    summary = "A conversation and everything said in it.",
    responses((status = 200, description = "The thread.", body = ThreadDetail), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    caller: Caller,
    Path((ws, id)): Path<(String, String)>,
) -> Result<Json<ThreadDetail>> {
    workspace(&ws)?;
    let t = app
        .threads
        .get(&ws, &caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    let messages = app
        .threads
        .messages(&ws, &caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    Ok(Json(ThreadDetail {
        id: t.id,
        title: t.title,
        created_ms: t.created_ms,
        updated_ms: t.updated_ms,
        messages: messages.into_iter().map(message_view).collect(),
    }))
}

fn sse(event: &RunEvent, run_id: &str) -> Event {
    let (name, data) = match event {
        RunEvent::Started { model } => (
            "run.started",
            serde_json::json!({"type": "run.started", "run_id": run_id, "model": model}),
        ),
        RunEvent::Delta { text } => (
            "message.delta",
            serde_json::json!({"type": "message.delta", "text": text}),
        ),
        RunEvent::Completed { text, usage } => (
            "run.completed",
            serde_json::json!({"type": "run.completed", "text": text, "input_tokens": usage.input_tokens, "output_tokens": usage.output_tokens}),
        ),
        RunEvent::Failed { reason } => (
            "run.failed",
            serde_json::json!({"type": "run.failed", "reason": reason}),
        ),
    };
    Event::default().event(name).data(data.to_string())
}

/// Drives one run to its end whether or not anyone is still listening, so an answer is kept even when the client goes away.
async fn drive(
    app: Shared,
    thread: String,
    run_id: String,
    history: Vec<loamz_agents_kernel::Message>,
    cancel: CancellationToken,
    tx: mpsc::Sender<Event>,
) {
    let model = app.model.clone();
    let events = run(&*model, history, app.limits);
    pin_mut!(events);
    loop {
        let next = tokio::select! {
            () = cancel.cancelled() => Some(RunEvent::Failed { reason: "stopped".into() }),
            e = events.next() => e,
        };
        let Some(event) = next else { break };
        let finished = match &event {
            RunEvent::Completed { text, usage } => Some(
                app.threads
                    .finish_run(
                        &thread,
                        &run_id,
                        Finished::Completed {
                            text,
                            usage: *usage,
                        },
                    )
                    .await,
            ),
            RunEvent::Failed { reason } => Some(
                app.threads
                    .finish_run(&thread, &run_id, Finished::Failed { reason })
                    .await,
            ),
            _ => None,
        };
        if let Some(Err(e)) = &finished {
            tracing::error!(error = %e, "could not record how a run ended");
        }
        // A client that has gone is not an error: the run goes on and its answer is kept.
        let _ = tx.send(sse(&event, &run_id)).await;
        if finished.is_some() {
            break;
        }
    }
    if let Ok(mut running) = app.running.lock() {
        running.remove(&thread);
    }
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/threads/{id}/messages", operation_id = "threads_send_message", tag = "threads", params(ThreadPath), request_body = NewMessage,
    summary = "Say something in a conversation; the agent's answer streams back.",
    description = "The answer is a server-sent event stream of `run.started`, `message.delta` and then `run.completed` or `run.failed` (see StreamEvent). The answer is kept in the thread even if the client disconnects. A thread answers one message at a time.",
    responses(
        (status = 200, description = "The stream of the run.", body = StreamEvent, content_type = "text/event-stream"),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The thread is still answering the last message.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn send(
    State(app): State<Shared>,
    caller: Caller,
    Path((ws, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Sse<impl Stream<Item = std::result::Result<Event, Infallible>>>> {
    workspace(&ws)?;
    let message: NewMessage = parse(&body)?;
    if message.text.trim().is_empty() || message.text.chars().count() > MAX_TEXT {
        return Err(Error::Invalid(format!(
            "a message is 1 to {MAX_TEXT} characters"
        )));
    }
    let start = match app
        .threads
        .begin_run(&ws, &caller.subject, &id, &message.text, app.model.name())
        .await?
    {
        Ok(start) => start,
        Err(Busy::NoSuchThread) => return Err(Error::NotFound),
        Err(Busy::Running) => {
            return Err(Error::Conflict(
                "the thread is still answering the last message".into(),
            ));
        }
    };
    let cancel = CancellationToken::new();
    if let Ok(mut running) = app.running.lock() {
        running.insert(id.clone(), cancel.clone());
    }
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(drive(app, id, start.run_id, start.history, cancel, tx));
    Ok(Sse::new(ReceiverStream::new(rx).map(Ok)).keep_alive(KeepAlive::default()))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/threads/{id}/stop", operation_id = "threads_stop", tag = "threads", params(ThreadPath),
    summary = "Stop the answer that is being written.",
    responses(
        (status = 204, description = "Stopped; the run ends as failed with the reason `stopped`."),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Nothing is being answered.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn stop(
    State(app): State<Shared>,
    caller: Caller,
    Path((ws, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    workspace(&ws)?;
    app.threads
        .get(&ws, &caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    let token = app.running.lock().ok().and_then(|r| r.get(&id).cloned());
    token
        .ok_or_else(|| Error::Conflict("nothing is being answered".into()))?
        .cancel();
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/threads", list)
        .post("/api/v1/workspaces/{ws}/threads", create)
        .get("/api/v1/workspaces/{ws}/threads/{id}", get)
        .post("/api/v1/workspaces/{ws}/threads/{id}/messages", send)
        .post("/api/v1/workspaces/{ws}/threads/{id}/stop", stop)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(create, list, get, send, stop),
    components(schemas(StreamEvent, Problem))
)]
pub struct Doc;
