//! A run of a thread: the model answering in the background, its events kept in the journal as they happen.

//! Conversations: make a thread, read it, and send a message (the answer streams back as server-sent events).

use std::sync::Arc;

use futures_util::{StreamExt, pin_mut};
use loamz_agents_kernel::{Message, RunEvent, Tool, run};
use loamz_agents_stores::Finished;
use std::time::Duration;

use crate::state::Shared;

/// What a run's event is called and what it carries, as it is written in the journal and sent to a stream.
pub(crate) fn journal(event: &RunEvent, run_id: &str) -> (&'static str, String) {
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
pub(crate) const FLUSH_EVERY: Duration = Duration::from_millis(400);

pub(crate) const FLUSH_CHARS: usize = 240;

pub(crate) struct Who {
    pub(super) ws: String,
    pub(super) owner: String,
    pub(super) thread: String,
    pub(super) run_id: String,
}

pub(crate) async fn write(app: &Shared, who: &Who, kind: &str, data: &str) {
    if let Err(e) = app.threads.append_event(&who.run_id, kind, data).await {
        tracing::error!(error = %e, run = %who.run_id, "could not write a run's event");
    }
    let _ = app.wake.send(who.run_id.clone());
}

/// Starts the loop of a run in a task of its own, read through a channel: waiting on it next to the heartbeat's timer then never drops a
/// wait that is half done (a tool's database read, say).
pub(crate) fn start(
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
pub(crate) async fn drive(
    app: Shared,
    who: Who,
    history: Vec<Message>,
    tools: Vec<Arc<dyn Tool>>,
    file_run: Option<Arc<crate::code::FileRun>>,
) {
    let (mut producer, mut events) = start(&app, tools, history);
    let mut beat = tokio::time::interval(FLUSH_EVERY);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut file_run = file_run;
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
        if matches!(event, RunEvent::Completed { .. } | RunEvent::Failed { .. }) {
            stop_and_clean(&app, &mut producer, file_run.take()).await;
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
    stop_and_clean(&app, &mut producer, file_run).await;
}

async fn stop_and_clean(
    app: &Shared,
    producer: &mut tokio::task::JoinHandle<()>,
    file_run: Option<Arc<crate::code::FileRun>>,
) {
    if !producer.is_finished() {
        producer.abort();
        let _ = producer.await;
    }
    if let (Some(code), Some(run)) = (&app.code, file_run) {
        code.finish_file_run(&run).await;
    }
}
