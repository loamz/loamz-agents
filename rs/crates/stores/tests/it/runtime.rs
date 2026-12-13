//! The whole runtime on a real database: servers that come, go and vanish while there is work.
#![allow(clippy::expect_used, clippy::panic)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use loamz_agents_runtime::{
    End, Ended, Executor, Halt, Kind, Limits, Places, Runtime, State, TaskError, Timing, Work,
};
use loamz_agents_stores::{Db, NewTask, Tasks};
use tokio::time::{Instant, sleep};

use crate::{
    db,
    tasks::{background, freeze, run_sql},
};

/// What a task does here is in its subject.
#[derive(Clone, Default)]
struct Script(Arc<Mutex<Vec<String>>>);

impl Script {
    fn started(&self) -> Vec<String> {
        self.0.lock().expect("lock").clone()
    }
}

#[async_trait]
impl Executor for Script {
    async fn run(&self, work: &Work) -> Result<Ended, TaskError> {
        self.0
            .lock()
            .expect("lock")
            .push(work.task.workspace.clone());
        match work.task.subject.as_str() {
            "quick" => sleep(Duration::from_millis(5)).await,
            "breaks" => panic!("on purpose"),
            "cannot save" => return Err(TaskError::Store("no disk".into())),
            "polite" => {
                return Ok(match work.halted().await {
                    Halt::Closing => Ended::Left,
                    _ => Ended::With(End::Done),
                });
            }
            "deaf" => std::future::pending().await,
            other => panic!("no such script: {other}"),
        }
        Ok(Ended::With(End::Done))
    }
}

const TIMING: Timing = Timing {
    beat: Duration::from_millis(50),
    look: Duration::from_millis(50),
    grace: Duration::from_millis(100),
};

async fn server(db: &Db, script: &Script, places: usize, time: Duration) -> Runtime {
    let limits = Limits { places, time };
    let runtime = Runtime::new(
        Arc::new(Tasks::new(db.clone())),
        Places::new(limits, limits, limits),
        TIMING,
    );
    runtime
        .start(HashMap::from([(
            Kind::Agent,
            Arc::new(script.clone()) as Arc<dyn Executor>,
        )]))
        .await;
    runtime
}

const LONG: Duration = Duration::from_mins(1);

async fn queue(tasks: &Tasks, workspace: &str, subject: &str) -> String {
    let new = NewTask {
        subject,
        ..background(workspace)
    };
    tasks.queue(&new).await.expect("queue")
}

/// Waits until a task is in this state, and tells why it failed if it did.
async fn until(tasks: &Tasks, id: &str, wanted: State) -> String {
    let begun = Instant::now();
    loop {
        let (state, reason) = tasks.state(id).await.expect("state").expect("a task");
        if state == wanted {
            return reason;
        }
        assert!(
            begun.elapsed() < Duration::from_secs(10),
            "{state:?} ({reason}), not {wanted:?}"
        );
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_small_workspace_does_not_wait_behind_a_big_one() {
    let database = db().await;
    let tasks = Tasks::new(database.clone());
    for _ in 0..200 {
        queue(&tasks, "big", "quick").await;
    }
    let mut small = Vec::new();
    for _ in 0..3 {
        small.push(queue(&tasks, "small", "quick").await);
    }
    let script = Script::default();
    let runtime = server(&database, &script, 8, LONG).await;
    for id in &small {
        until(&tasks, id, State::Done).await;
    }
    let started = script.started();
    let last = started.iter().rposition(|w| w == "small").expect("small");
    assert!(last < 40, "the small workspace waited for {last} others");
    runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_server_goes_on_when_one_shuts_down_or_vanishes() {
    let database = db().await;
    let tasks = Tasks::new(database.clone());
    let script = Script::default();
    let first = server(&database, &script, 4, LONG).await;
    let id = queue(&tasks, "w1", "polite").await;
    until(&tasks, &id, State::Running).await;
    while script.started().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    first.close().await;
    assert_eq!(
        tasks.state(&id).await.expect("state").expect("task").0,
        State::Running
    );

    let second = server(&database, &script, 4, LONG).await;
    while script.started().len() < 2 {
        sleep(Duration::from_millis(5)).await;
    }
    second.stop("w1", &id).await.expect("stop");
    until(&tasks, &id, State::Stopped).await;

    // A task whose server vanishes every time is closed, not tried for ever.
    let id = queue(&tasks, "w1", "deaf").await;
    until(&tasks, &id, State::Running).await;
    let begun = Instant::now();
    while tasks.state(&id).await.expect("state").expect("task").0 == State::Running {
        assert!(begun.elapsed() < Duration::from_secs(10), "never closed");
        freeze(&database).await;
        sleep(Duration::from_millis(60)).await;
    }
    let (state, reason) = tasks.state(&id).await.expect("state").expect("task");
    assert_eq!(state, State::Failed);
    assert!(reason.contains("lost several times"), "{reason}");
    second.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_task_runs_for_ever() {
    let database = db().await;
    let tasks = Tasks::new(database.clone());
    let script = Script::default();
    let runtime = server(&database, &script, 8, Duration::from_millis(300)).await;

    let deaf = queue(&tasks, "w1", "deaf").await;
    let reason = until(&tasks, &deaf, State::Failed).await;
    assert!(reason.contains("time limit"), "{reason}");

    let breaks = queue(&tasks, "w1", "breaks").await;
    let reason = until(&tasks, &breaks, State::Failed).await;
    assert!(reason.contains("our side"), "{reason}");

    let broken = queue(&tasks, "w1", "cannot save").await;
    let reason = until(&tasks, &broken, State::Failed).await;
    assert!(reason.contains("several times"), "{reason}");

    // Asked to stop, it gets its grace and is closed then, whether it listens or not.
    let stopped = queue(&tasks, "w1", "deaf").await;
    until(&tasks, &stopped, State::Running).await;
    runtime.stop("w1", &stopped).await.expect("stop");
    until(&tasks, &stopped, State::Stopped).await;
    run_sql(&database, "DELETE FROM tasks").await;
    runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn work_starts_when_it_is_queued_not_at_the_next_look() {
    let database = db().await;
    let tasks = Tasks::new(database.clone());
    let script = Script::default();
    let limits = Limits {
        places: 4,
        time: LONG,
    };
    let runtime = Runtime::new(
        Arc::new(Tasks::new(database.clone())),
        Places::new(limits, limits, limits),
        Timing::default(),
    );
    runtime
        .start(HashMap::from([(
            Kind::Agent,
            Arc::new(script.clone()) as Arc<dyn Executor>,
        )]))
        .await;
    // Long enough for the first look and for PostgreSQL to have our ear.
    sleep(Duration::from_millis(500)).await;
    let begun = Instant::now();
    let id = queue(&tasks, "w1", "quick").await;
    until(&tasks, &id, State::Done).await;
    assert!(
        begun.elapsed() < Duration::from_secs(2),
        "{:?}",
        begun.elapsed()
    );
    // The same for work that is due a little later, and for a stop.
    let due = queue_later(&tasks, 700).await;
    until(&tasks, &due, State::Done).await;
    assert!(begun.elapsed() < Duration::from_secs(4));
    let id = queue(&tasks, "w1", "polite").await;
    until(&tasks, &id, State::Running).await;
    let begun = Instant::now();
    runtime.stop("w1", &id).await.expect("stop");
    until(&tasks, &id, State::Stopped).await;
    assert!(begun.elapsed() < Duration::from_secs(2));
    runtime.close().await;
}

/// A quick task that is due some milliseconds from now, by the database's clock.
async fn queue_later(tasks: &Tasks, ms: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_millis();
    let new = NewTask {
        subject: "quick",
        due_ms: Some(i64::try_from(now).expect("now") + ms),
        ..background("w1")
    };
    tasks.queue(&new).await.expect("queue")
}
