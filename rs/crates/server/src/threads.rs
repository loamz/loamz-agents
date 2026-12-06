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
use loamz_agents_stores::{Busy, Deletion, Finished, RunAgent, StoredMessage, TERMINAL, Thread};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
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
    /// For a `tool` message: the call did not succeed.
    failed: bool,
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
        failed: m.failed,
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

/// What to rename a thread to.
#[derive(Deserialize, ToSchema)]
struct Rename {
    /// The new title: not empty, at most 200 characters.
    title: String,
}

#[utoipa::path(
    patch, path = "/api/v1/workspaces/{ws}/threads/{id}", operation_id = "threads_rename", tag = "threads", params(ThreadPath), request_body = Rename,
    summary = "Renames a conversation.",
    responses(
        (status = 204, description = "Renamed."),
        (status = 400, description = "The title is empty or too long.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn rename(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let title = parse::<Rename>(&body)?.title;
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE {
        return Err(Error::Invalid(format!(
            "a title is 1 to {MAX_TITLE} characters"
        )));
    }
    if !app
        .threads
        .rename(&m.ws, &m.caller.subject, &id, title)
        .await?
    {
        return Err(Error::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/threads/{id}", operation_id = "threads_delete", tag = "threads", params(ThreadPath),
    summary = "Deletes a conversation: what was said, and the files it made. The tokens it used stay counted.",
    responses(
        (status = 204, description = "Deleted."),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "It is still being answered; it was told to stop. Ask again.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn delete_thread(
    State(app): State<Shared>,
    m: Member,
    Path((_, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    match app.threads.delete(&m.ws, &m.caller.subject, &id).await? {
        Deletion::Done => {
            crate::code::forget(&app, &m.ws, &id).await?;
            Ok(StatusCode::NO_CONTENT)
        }
        Deletion::NotFound => Err(Error::NotFound),
        Deletion::Busy => Err(Error::Conflict(
            "the conversation is still being answered; it was told to stop, ask again".into(),
        )),
    }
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

/// What a run's event is called and what it carries, as it is written in the journal and sent to a stream.
fn journal(event: &RunEvent, run_id: &str) -> (&'static str, String) {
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
    (name, data.to_string())
}

/// Written down at least this often, and no larger than this: pieces of an answer go to the journal in batches, not one row a word.
const FLUSH_EVERY: Duration = Duration::from_millis(400);
const FLUSH_CHARS: usize = 240;

struct Who {
    ws: String,
    owner: String,
    thread: String,
    run_id: String,
}

async fn write(app: &Shared, who: &Who, kind: &str, data: &str) {
    if let Err(e) = app.threads.append_event(&who.run_id, kind, data).await {
        tracing::error!(error = %e, run = %who.run_id, "could not write a run's event");
    }
    let _ = app.wake.send(who.run_id.clone());
}

/// Starts the loop of a run in a task of its own, read through a channel: waiting on it next to the heartbeat's timer then never drops a
/// wait that is half done (a tool's database read, say).
fn start(
    app: &Shared,
    tools: Vec<Arc<dyn Tool>>,
    history: Vec<Message>,
) -> (
    tokio::task::JoinHandle<()>,
    tokio::sync::mpsc::Receiver<RunEvent>,
) {
    let (sender, events) = tokio::sync::mpsc::channel(32);
    let (model, limits) = (app.model.clone(), app.limits);
    let producer = tokio::spawn(async move {
        let stream = run(model, tools, history, limits);
        pin_mut!(stream);
        while let Some(event) = stream.next().await {
            if sender.send(event).await.is_err() {
                break;
            }
        }
    });
    (producer, events)
}

/// Drives one run to its end, writing everything it does into the database as it happens. Nobody has to be listening: the answer is
/// kept, a stream can be opened or re-opened from any server, and a stop is a flag in the database that this loop looks for.
async fn drive(app: Shared, who: Who, history: Vec<Message>, tools: Vec<Arc<dyn Tool>>) {
    let (producer, mut events) = start(&app, tools, history);
    let mut beat = tokio::time::interval(FLUSH_EVERY);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut pending = String::new();
    loop {
        let next = tokio::select! {
            _ = beat.tick() => {
                if !pending.is_empty() {
                    let text = std::mem::take(&mut pending);
                    write(&app, &who, "message.delta", &serde_json::json!({"type": "message.delta", "text": text}).to_string()).await;
                }
                match app.threads.heartbeat(&who.run_id).await {
                    Ok(true) => Some(RunEvent::Failed { reason: "stopped".into() }),
                    Ok(false) => continue,
                    Err(e) => {
                        tracing::error!(error = %e, run = %who.run_id, "could not tell the database a run is alive");
                        continue;
                    }
                }
            }
            e = events.recv() => e,
        };
        let Some(event) = next else { break };
        if let RunEvent::Delta { text } = &event {
            pending.push_str(text);
            if pending.chars().count() >= FLUSH_CHARS {
                let text = std::mem::take(&mut pending);
                write(
                    &app,
                    &who,
                    "message.delta",
                    &serde_json::json!({"type": "message.delta", "text": text}).to_string(),
                )
                .await;
            }
            continue;
        }
        if !pending.is_empty() {
            let text = std::mem::take(&mut pending);
            write(
                &app,
                &who,
                "message.delta",
                &serde_json::json!({"type": "message.delta", "text": text}).to_string(),
            )
            .await;
        }
        let (kind, data) = journal(&event, &who.run_id);
        let finished = match &event {
            RunEvent::Completed {
                transcript, usage, ..
            } => Some(
                app.threads
                    .finish_run(
                        &who.ws,
                        &who.owner,
                        &who.thread,
                        &who.run_id,
                        Finished::Completed {
                            transcript,
                            usage: *usage,
                        },
                        &data,
                    )
                    .await,
            ),
            RunEvent::Failed { reason } => Some(
                app.threads
                    .finish_run(
                        &who.ws,
                        &who.owner,
                        &who.thread,
                        &who.run_id,
                        Finished::Failed { reason },
                        &data,
                    )
                    .await,
            ),
            _ => None,
        };
        match finished {
            Some(result) => {
                if let Err(e) = result {
                    tracing::error!(error = %e, run = %who.run_id, "could not record how a run ended");
                }
                let _ = app.wake.send(who.run_id.clone());
                break;
            }
            None => write(&app, &who, kind, &data).await,
        }
    }
    // A stopped run's loop is not left running.
    producer.abort();
}

/// A run's events from `after`, as they are written, until the one that ends it. Read from the database, so any server can serve it,
/// and a client that was cut off can ask again from the last event it saw.
fn tail(
    app: Shared,
    who: Who,
    after: i64,
) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let stream = async_stream::stream! {
        let mut cursor = after;
        let mut wake = app.wake.subscribe();
        loop {
            let Ok(Some(batch)) = app.threads.events_after(&who.ws, &who.owner, &who.thread, &who.run_id, cursor).await else { break };
            let mut ended = false;
            for e in batch {
                cursor = e.seq;
                ended |= TERMINAL.contains(&e.kind.as_str());
                yield Ok(Event::default().id(e.seq.to_string()).event(e.kind).data(e.data));
            }
            if ended {
                break;
            }
            tokio::select! {
                _ = wake.recv() => {}
                () = tokio::time::sleep(Duration::from_millis(250)) => {}
            }
        }
    };
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// What the thread's agent says: its instructions, the tools it has and the catalogs it may read; the version it runs as. The plain
/// assistant has none of these.
struct Setup {
    agent: RunAgent,
    instructions: Option<String>,
    tool_names: Vec<String>,
    catalogs: Vec<String>,
    knowledge: Vec<String>,
    skills: Vec<loamz_agents_stores::SkillRef>,
    /// The tool that loads a skill the person switched on in the marketplace (the plain assistant only).
    switched_skills: Option<Arc<dyn loamz_agents_kernel::Tool>>,
}

async fn setup(app: &Shared, m: &Member, thread: &Thread) -> Result<Setup> {
    if thread.agent_id.is_empty() {
        // The plain assistant has what the person switched on in the marketplace.
        let on = crate::marketplace::switched_on(app, m).await?;
        return Ok(Setup {
            agent: RunAgent::default(),
            instructions: on.instructions,
            tool_names: on.tool_names,
            catalogs: vec![],
            knowledge: vec![],
            skills: vec![],
            switched_skills: on.skill_tool,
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
        knowledge: v.knowledge,
        skills: v.skills,
        switched_skills: None,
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
        (status = 409, description = "The thread is still answering the last message, or its agent is gone or not published.", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "The workspace has used what its budget allows.", body = Problem, content_type = "application/problem+json")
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
    let mut setup = setup(&app, &m, &thread).await?;
    let mut tools = if setup.tool_names.is_empty() {
        vec![]
    } else {
        let token = crate::tools::data_token(&app, &m.caller.token).await?;
        crate::tools::assemble(
            &app,
            &m.ws,
            &token,
            &setup.tool_names,
            &setup.catalogs,
            &setup.knowledge,
            &crate::code::Session::Conversation(id.clone()),
        )
        .await?
    };
    tools.extend(setup.switched_skills.take());
    if let Some(instructions) = &mut setup.instructions
        && let Some(tool) =
            crate::skills::for_run(&app.skills, &m.ws, &setup.skills, instructions).await?
    {
        tools.push(tool);
    }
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
        Err(Busy::OverBudget(window)) => {
            return Err(Error::Exhausted(format!(
                "the workspace has used its {} token limit",
                window.label()
            )));
        }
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
    let who = Who {
        ws: m.ws.clone(),
        owner: m.caller.subject.clone(),
        thread: id,
        run_id: start.run_id,
    };
    let watch = Who {
        ws: who.ws.clone(),
        owner: who.owner.clone(),
        thread: who.thread.clone(),
        run_id: who.run_id.clone(),
    };
    tokio::spawn(drive(app.clone(), who, history, tools));
    Ok(tail(app, watch, 0))
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct RunPath {
    ws: String,
    /// The thread's id.
    id: String,
    /// The run's id (the first event of the stream, `run.started`, says it).
    run: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct After {
    /// Only events after this number; each event's `id` is its number. Left out, from the start.
    after: Option<i64>,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/threads/{id}/runs/{run}/events", operation_id = "threads_run_events", tag = "threads", params(RunPath, After),
    summary = "A run's events again, or the rest of them: the stream a message gave, from where a client stopped.",
    description = "The same server-sent events as the stream a message gives, read from what was written down; it ends with the event that ends the run. Pass `after` (or the `Last-Event-ID` header) to carry on from the last event seen.",
    responses(
        (status = 200, description = "The stream of the run.", body = StreamEvent, content_type = "text/event-stream"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "It is not the person's, or does not exist.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn run_events(
    State(app): State<Shared>,
    m: Member,
    Path((_, id, run)): Path<(String, String, String)>,
    axum::extract::Query(q): axum::extract::Query<After>,
    headers: axum::http::HeaderMap,
) -> Result<Sse<impl Stream<Item = std::result::Result<Event, Infallible>>>> {
    let after = q
        .after
        .or_else(|| {
            headers
                .get("last-event-id")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(0);
    app.threads
        .events_after(&m.ws, &m.caller.subject, &id, &run, after)
        .await?
        .ok_or(Error::NotFound)?;
    Ok(tail(
        app,
        Who {
            ws: m.ws,
            owner: m.caller.subject,
            thread: id,
            run_id: run,
        },
        after,
    ))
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
    if app
        .threads
        .request_stop(&m.ws, &m.caller.subject, &id)
        .await?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::Conflict("nothing is being answered".into()))
    }
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/threads", list)
        .post("/api/v1/workspaces/{ws}/threads", create)
        .get("/api/v1/workspaces/{ws}/threads/{id}", get)
        .patch("/api/v1/workspaces/{ws}/threads/{id}", rename)
        .delete("/api/v1/workspaces/{ws}/threads/{id}", delete_thread)
        .post("/api/v1/workspaces/{ws}/threads/{id}/messages", send)
        .get(
            "/api/v1/workspaces/{ws}/threads/{id}/runs/{run}/events",
            run_events,
        )
        .post("/api/v1/workspaces/{ws}/threads/{id}/stop", stop)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(create, list, get, rename, delete_thread, send, run_events, stop),
    components(schemas(StreamEvent, Problem))
)]
pub struct Doc;
