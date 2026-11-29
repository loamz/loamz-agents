//! Conversations: make a thread, read it, and send a message (the answer streams back as server-sent events).

use std::{convert::Infallible, sync::Arc};

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
};
use futures_util::{Stream, StreamExt, pin_mut};
use loamz_agents_kernel::{Message, Role, RunEvent, Tool, run};
use loamz_agents_stores::{Busy, Finished, RunAgent, StoredMessage, Thread};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
    tools::data_tools,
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
    /// The agent it talks to; empty for the plain assistant.
    agent_id: String,
    created_ms: i64,
    updated_ms: i64,
}

fn thread_view(t: Thread) -> ThreadView {
    ThreadView {
        id: t.id,
        title: t.title,
        agent_id: t.agent_id,
        created_ms: t.created_ms,
        updated_ms: t.updated_ms,
    }
}

#[derive(Serialize, ToSchema)]
struct ThreadList {
    /// The person's threads in the workspace, the one touched last first.
    items: Vec<ThreadView>,
}

/// A tool the assistant asked for.
#[derive(Serialize, ToSchema)]
struct ToolCallView {
    id: String,
    name: String,
    arguments: serde_json::Value,
}

/// One thing said in a thread, or done in it.
#[derive(Serialize, ToSchema)]
struct MessageView {
    id: String,
    /// `user`, `assistant`, or `tool` (a tool's answer).
    role: String,
    text: String,
    /// The tools the assistant asked for in this turn.
    calls: Vec<ToolCallView>,
    /// For a `tool` message: the call it answers.
    call_id: Option<String>,
    created_ms: i64,
}

fn message_view(m: StoredMessage) -> MessageView {
    MessageView {
        id: m.id,
        role: m.role.as_str().to_owned(),
        text: m.text,
        calls: m
            .calls
            .into_iter()
            .map(|c| ToolCallView {
                id: c.id,
                name: c.name,
                arguments: c.arguments,
            })
            .collect(),
        call_id: m.call_id,
        created_ms: m.created_ms,
    }
}

/// A thread and everything said in it.
#[derive(Serialize, ToSchema)]
struct ThreadDetail {
    id: String,
    title: String,
    agent_id: String,
    created_ms: i64,
    updated_ms: i64,
    messages: Vec<MessageView>,
}

/// What to make a thread with. Both are optional.
#[derive(Deserialize, ToSchema)]
struct NewThread {
    /// Left out, the thread is titled by what is first said in it.
    title: Option<String>,
    /// An agent of the workspace to talk to; left out, the plain assistant.
    agent_id: Option<String>,
}

/// What the person says.
#[derive(Deserialize, ToSchema)]
struct NewMessage {
    text: String,
}

/// One event of a stream, in the order sent: `run.started`, any number of `message.delta`, `tool.started` and `tool.finished`, then one of `run.completed` and `run.failed`.
#[derive(Serialize, ToSchema)]
#[serde(tag = "type")]
#[allow(dead_code)]
enum StreamEvent {
    #[serde(rename = "run.started")]
    RunStarted { run_id: String, model: String },
    #[serde(rename = "message.delta")]
    MessageDelta { text: String },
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
        output_tokens: u64,
    },
    #[serde(rename = "run.failed")]
    RunFailed { reason: String },
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/threads", operation_id = "threads_create", tag = "threads", params(WorkspacePath), request_body(content = NewThread, description = "Optional."),
    summary = "Start a conversation, with the plain assistant or with an agent of the workspace.",
    responses(
        (status = 201, description = "The new, empty thread.", body = ThreadView),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to, or the agent is not visible to them.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn create(
    State(app): State<Shared>,
    m: Member,
    body: Bytes,
) -> Result<(StatusCode, Json<ThreadView>)> {
    let req = if body.is_empty() {
        NewThread {
            title: None,
            agent_id: None,
        }
    } else {
        parse::<NewThread>(&body)?
    };
    let title = req.title.unwrap_or_default();
    if title.chars().count() > MAX_TITLE {
        return Err(Error::Invalid(format!(
            "a title is at most {MAX_TITLE} characters"
        )));
    }
    let agent_id = req.agent_id.unwrap_or_default();
    if !agent_id.is_empty() {
        let agent = app
            .agents
            .get(&m.ws, &agent_id)
            .await?
            .ok_or(Error::NotFound)?;
        if agent.owner != m.caller.subject && agent.published_version == 0 {
            return Err(Error::NotFound);
        }
    }
    let t = app
        .threads
        .create(&m.ws, &m.caller.subject, &title, &agent_id)
        .await?;
    Ok((StatusCode::CREATED, Json(thread_view(t))))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/threads", operation_id = "threads_list", tag = "threads", params(WorkspacePath),
    summary = "The person's conversations in the workspace.",
    responses((status = 200, description = "The threads.", body = ThreadList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(State(app): State<Shared>, m: Member) -> Result<Json<ThreadList>> {
    let items = app
        .threads
        .list(&m.ws, &m.caller.subject)
        .await?
        .into_iter()
        .map(thread_view)
        .collect();
    Ok(Json(ThreadList { items }))
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/threads/{id}", operation_id = "threads_get", tag = "threads", params(ThreadPath),
    summary = "A conversation and everything said in it, including what the tools answered.",
    responses((status = 200, description = "The thread.", body = ThreadDetail), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"))
)]
async fn get(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<Json<ThreadDetail>> {
    let t = app
        .threads
        .get(&m.ws, &m.caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    let messages = app
        .threads
        .messages(&m.ws, &m.caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    Ok(Json(ThreadDetail {
        id: t.id,
        title: t.title,
        agent_id: t.agent_id,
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
        RunEvent::ToolStarted {
            id,
            name,
            arguments,
        } => (
            "tool.started",
            serde_json::json!({"type": "tool.started", "id": id, "name": name, "arguments": arguments}),
        ),
        RunEvent::ToolFinished {
            id,
            name,
            ok,
            output,
        } => (
            "tool.finished",
            serde_json::json!({"type": "tool.finished", "id": id, "name": name, "ok": ok, "output": output}),
        ),
        RunEvent::Completed { text, usage, .. } => (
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
    history: Vec<Message>,
    tools: Vec<Arc<dyn Tool>>,
    cancel: CancellationToken,
    tx: mpsc::Sender<Event>,
) {
    let events = run(app.model.clone(), tools, history, app.limits);
    pin_mut!(events);
    loop {
        let next = tokio::select! {
            () = cancel.cancelled() => Some(RunEvent::Failed { reason: "stopped".into() }),
            e = events.next() => e,
        };
        let Some(event) = next else { break };
        let finished = match &event {
            RunEvent::Completed {
                transcript, usage, ..
            } => Some(
                app.threads
                    .finish_run(
                        &thread,
                        &run_id,
                        Finished::Completed {
                            transcript,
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

/// What the thread's agent says: its instructions, the tools it has and the catalogs it may read; the version it runs as. The plain
/// assistant has none of these.
struct Setup {
    agent: RunAgent,
    instructions: Option<String>,
    tool_names: Vec<String>,
    catalogs: Vec<String>,
}

async fn setup(app: &Shared, m: &Member, thread: &Thread) -> Result<Setup> {
    if thread.agent_id.is_empty() {
        return Ok(Setup {
            agent: RunAgent::default(),
            instructions: None,
            tool_names: vec![],
            catalogs: vec![],
        });
    }
    let agent = app
        .agents
        .get(&m.ws, &thread.agent_id)
        .await?
        .ok_or_else(|| Error::Conflict("the agent of this conversation was deleted".into()))?;
    // The workspace talks to what is published; its maker also to a version not yet published.
    let version = if agent.published_version > 0 {
        agent.published_version
    } else if agent.owner == m.caller.subject {
        agent.latest_version
    } else {
        return Err(Error::Conflict(
            "the agent of this conversation is not published".into(),
        ));
    };
    let v = app
        .agents
        .version(&agent.id, version)
        .await?
        .ok_or(Error::Internal)?;
    Ok(Setup {
        agent: RunAgent {
            id: agent.id,
            version,
        },
        instructions: Some(v.instructions),
        tool_names: v.tools,
        catalogs: v.catalogs,
    })
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/threads/{id}/messages", operation_id = "threads_send_message", tag = "threads", params(ThreadPath), request_body = NewMessage,
    summary = "Say something in a conversation; the answer streams back.",
    description = "The answer is a server-sent event stream of `run.started`, `message.delta`, `tool.started` and `tool.finished`, and then `run.completed` or `run.failed` (see StreamEvent). The answer and what the tools returned are kept in the thread even if the client disconnects. A thread answers one message at a time. An agent reads data as the person and only in the catalogs it was given.",
    responses(
        (status = 200, description = "The stream of the run.", body = StreamEvent, content_type = "text/event-stream"),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The thread is still answering the last message, or its agent is gone or not published.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn send(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<Sse<impl Stream<Item = std::result::Result<Event, Infallible>>>> {
    let message: NewMessage = parse(&body)?;
    if message.text.trim().is_empty() || message.text.chars().count() > MAX_TEXT {
        return Err(Error::Invalid(format!(
            "a message is 1 to {MAX_TEXT} characters"
        )));
    }
    let thread = app
        .threads
        .get(&m.ws, &m.caller.subject, &id)
        .await?
        .ok_or(Error::NotFound)?;
    let setup = setup(&app, &m, &thread).await?;
    let tools = if setup.tool_names.is_empty() {
        vec![]
    } else {
        let token = app.data.token_for(&m.caller.token).await?;
        data_tools(&app.data, &token, &m.ws, &setup.catalogs, &setup.tool_names)
    };
    let start = match app
        .threads
        .begin_run(
            &m.ws,
            &m.caller.subject,
            &id,
            &message.text,
            app.model.name(),
            &setup.agent,
        )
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
    let mut history = start.history;
    if let Some(instructions) = setup.instructions {
        history.insert(0, Message::new(Role::System, instructions));
    }
    let cancel = CancellationToken::new();
    if let Ok(mut running) = app.running.lock() {
        running.insert(id.clone(), cancel.clone());
    }
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(drive(app, id, start.run_id, history, tools, cancel, tx));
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
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    app.threads
        .get(&m.ws, &m.caller.subject, &id)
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
