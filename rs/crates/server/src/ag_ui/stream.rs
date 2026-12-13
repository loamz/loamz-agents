//! One AG-UI run, as a stream of server-sent events: what the agent does in the customer's conversation from the moment it takes their
//! message (or an answer to its question) until that answer ends. A lost connection does not stop the answer: the client comes back
//! with the same thread and reads it.

use std::{convert::Infallible, time::Duration};

use axum::response::sse::Event;
use futures_util::Stream;
use loamz_agents_runtime::{Seen, Watch};
use loamz_agents_stores::{Doing, Talk};
use serde_json::Value;

use super::{
    resume::Refusal,
    translate::{Ending, Translator, error, snapshot},
};
use crate::state::Shared;

/// How often a stream checks that its key still opens the deployment, and whether an answer it waits for ended unseen.
const CHECK_EVERY: Duration = Duration::from_secs(10);
/// No run is followed longer: a turn has its own, shorter time limit.
const LONGEST: Duration = Duration::from_mins(30);

/// Where a run begins.
pub(super) enum Start {
    /// From the moment the agent takes this message (its id in the conversation).
    Message(String),
    /// From the next turn: the one an answer to an interrupt gives it.
    Turn,
    /// Again: the saved conversation, then what is being written.
    Rejoin,
}

/// What the run is about.
pub(super) struct Followed {
    pub app: Shared,
    pub workspace: String,
    pub session: String,
    pub key: String,
    pub thread: String,
    pub run_id: String,
}

#[allow(clippy::unnecessary_wraps)] // A stream's items are results, as axum's server-sent events take them.
fn send(value: &Value) -> Result<Event, Infallible> {
    Ok(Event::default().data(value.to_string()))
}

/// How a conversation that is not working ended, if it is not working.
fn idle(doing: &Doing) -> Option<Ending> {
    match doing {
        Doing::Working | Doing::InLine => None,
        Doing::Nothing => Some(Ending::Finished),
        Doing::Waiting => Some(Ending::Waiting),
        Doing::Failed(why) => Some(Ending::Failed(why.clone())),
    }
}

/// Whether the part opens the run: until it does, what comes belongs to an earlier answer.
fn opens(start: &Start, kind: &str, data: &str) -> bool {
    match start {
        Start::Message(id) => {
            kind == "message.taken"
                && serde_json::from_str::<Value>(data)
                    .is_ok_and(|v| v.get("id").and_then(Value::as_str) == Some(id))
        }
        Start::Turn => kind == "run.started",
        Start::Rejoin => true,
    }
}

pub(super) fn events(
    run: Followed,
    mut watch: Watch,
    start: Start,
) -> impl Stream<Item = Result<Event, Infallible>> {
    async_stream::stream! {
        let Followed { app, workspace, session, key, thread, run_id } = run;
        let talk = async || app.sessions.talk(&workspace, &session).await;
        let mut t = Translator::new(&thread, &run_id);
        yield send(&t.started());
        let mut open = matches!(start, Start::Rejoin);
        if open {
            let Ok(Talk { said, doing, asks, .. }) = talk().await else {
                yield send(&error("the conversation cannot be read now", "unavailable"));
                return;
            };
            yield send(&snapshot(&said));
            if let Some(ending) = idle(&doing) {
                for event in t.ended(&ending, &asks) { yield send(&event); }
                return;
            }
        }
        let mut checks = tokio::time::interval_at(tokio::time::Instant::now() + CHECK_EVERY, CHECK_EVERY);
        let longest = tokio::time::sleep(LONGEST);
        tokio::pin!(longest);
        loop {
            let seen = tokio::select! {
                seen = watch.next() => Some(seen),
                _ = checks.tick() => None,
                () = app.runtime.closed() => return,
                () = &mut longest => {
                    yield send(&error("the answer took too long to follow; ask again to read it", "timeout"));
                    return;
                }
            };
            let mut ending = None;
            let mut reread = false;
            match seen {
                Some(Seen::Parts(parts)) => {
                    for part in parts {
                        if !open {
                            open = opens(&start, part.kind, &part.data);
                            continue;
                        }
                        let out = t.part(part.kind, &part.data);
                        for event in &out.events { yield send(event); }
                        reread |= out.snapshot;
                        if out.end.is_some() {
                            ending = out.end;
                            break;
                        }
                    }
                }
                Some(Seen::Behind) => reread = true,
                None => {
                    if !app.deployments.key_opens(&key).await.unwrap_or(true) {
                        yield send(&error("the key was revoked, or the deployment was switched off", "forbidden"));
                        return;
                    }
                    // An answer that ended while its events were missed is read from what was saved.
                    if !open {
                        reread = true;
                    }
                }
            }
            if reread || ending.is_some() {
                let Ok(Talk { said, unread, doing, asks }) = talk().await else {
                    yield send(&error("the conversation cannot be read now", "unavailable"));
                    return;
                };
                if reread {
                    for event in t.close() { yield send(&event); }
                    yield send(&snapshot(&said));
                    let taken = match &start {
                        Start::Message(id) => unread.iter().all(|waits| waits.id != *id),
                        _ => true,
                    };
                    if ending.is_none() && taken {
                        open = true;
                        ending = idle(&doing);
                    }
                }
                if let Some(ending) = ending {
                    for event in t.ended(&ending, &asks) { yield send(&event); }
                    return;
                }
            }
        }
    }
}

/// A stream that is refused before it starts: the run, and why not.
pub(super) fn refused(
    thread: &str,
    run: &str,
    refusal: Refusal,
) -> impl Stream<Item = Result<Event, Infallible>> + use<> {
    let t = Translator::new(thread, run);
    let events = [t.started(), error(refusal.message(), refusal.code())];
    futures_util::stream::iter(
        events
            .into_iter()
            .map(|event| send(&event))
            .collect::<Vec<_>>(),
    )
}
