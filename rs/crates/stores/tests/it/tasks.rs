//! Who gets a task, who keeps it and what a server that lost it can still do: nothing.
#![allow(clippy::expect_used)]

use std::collections::HashSet;

use loamz_agents_runtime::{
    Abandoned, End, Kind, Lane, Owned, State, Stopping, Task, TaskError, TaskStore as _,
};
use loamz_agents_stores::{Db, NewTask, Tasks};

use crate::db;

pub(crate) const fn background(workspace: &str) -> NewTask<'_> {
    NewTask {
        workspace,
        kind: Kind::Agent,
        subject: "s",
        line: None,
        lane: Lane::Background,
        due_ms: None,
        person: None,
        pinned: "",
    }
}

async fn take(tasks: &Tasks, server: &str, limit: usize) -> Vec<Task> {
    tasks
        .take(server, Lane::Background, "w1", limit)
        .await
        .expect("take")
}

async fn one(tasks: &Tasks, server: &str) -> Task {
    take(tasks, server, 1).await.pop().expect("a task")
}

pub(crate) async fn run_sql(db: &Db, sql: &'static str) {
    sqlx::query(sql).execute(db.pool()).await.expect("sql");
}

/// Every lease is over, as if the servers that had them froze.
pub(crate) async fn freeze(db: &Db) {
    run_sql(
        db,
        "UPDATE tasks SET lease_ms = 5 WHERE state = 'running' AND lease_ms > 0",
    )
    .await;
}

async fn take_over(tasks: &Tasks, server: &str) -> Vec<Task> {
    tasks
        .take_over(server, Lane::Background, 10)
        .await
        .expect("take over")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn servers_that_look_at_once_never_get_the_same_task() {
    let tasks = Tasks::new(db().await);
    for _ in 0..60 {
        tasks.queue(&background("w1")).await.expect("queue");
    }
    let servers: Vec<_> = (0..6)
        .map(|n| {
            let tasks = tasks.clone();
            tokio::spawn(async move {
                let mut got = Vec::new();
                for _ in 0..30 {
                    got.extend(take(&tasks, &format!("s{n}"), 3).await);
                }
                got
            })
        })
        .collect();
    let mut got = Vec::new();
    for server in servers {
        got.extend(server.await.expect("server"));
    }
    let ids: HashSet<_> = got.iter().map(|t| t.owned.id.clone()).collect();
    assert_eq!((got.len(), ids.len()), (60, 60));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn a_line_has_one_running_and_one_queued() {
    let tasks = Tasks::new(db().await);
    let next = NewTask {
        line: Some("session"),
        ..background("w1")
    };
    let first = tasks.queue(&next).await.expect("queue");
    assert_eq!(tasks.queue(&next).await.expect("queue"), first);
    let running = one(&tasks, "a").await;

    let second = tasks.queue(&next).await.expect("queue");
    assert_ne!(second, first);
    let others = (0..6).map(|n| {
        let tasks = tasks.clone();
        tokio::spawn(async move { take(&tasks, &format!("s{n}"), 5).await.len() })
    });
    for other in others.collect::<Vec<_>>() {
        assert_eq!(other.await.expect("server"), 0);
    }
    tasks
        .finish(&running.owned, &End::Done)
        .await
        .expect("finish");
    assert_eq!(one(&tasks, "b").await.owned.id, second);
}

#[tokio::test]
async fn a_task_comes_when_it_is_due_and_an_earlier_reason_moves_it_forward() {
    let tasks = Tasks::new(db().await);
    let far = NewTask {
        line: Some("session"),
        due_ms: Some(i64::MAX / 2),
        ..background("w1")
    };
    let id = tasks.queue(&far).await.expect("queue");
    assert!(take(&tasks, "a", 5).await.is_empty());
    let due = tasks.due(Lane::Background).await.expect("due");
    assert_eq!(due.workspaces, [("w1".to_owned(), i64::MAX / 2)]);
    assert!(due.now_ms > 1_700_000_000_000);
    assert!(
        tasks
            .due(Lane::Chat)
            .await
            .expect("due")
            .workspaces
            .is_empty()
    );

    let soon = NewTask {
        due_ms: None,
        ..far
    };
    assert_eq!(tasks.queue(&soon).await.expect("queue"), id);
    assert_eq!(tasks.queue(&far).await.expect("queue"), id);
    assert_eq!(one(&tasks, "a").await.owned.id, id);
}

#[tokio::test]
async fn a_server_that_froze_cannot_save() {
    let database = db().await;
    let tasks = Tasks::new(database.clone());
    let id = tasks.queue(&background("w1")).await.expect("queue");
    let old = one(&tasks, "a").await;
    freeze(&database).await;

    // Its time is over, even though nobody else has the task yet: no beat and no save brings it back.
    assert!(tasks.beat("a").await.expect("beat").is_empty());
    assert!(matches!(
        tasks.finish(&old.owned, &End::Done).await,
        Err(TaskError::Lost)
    ));
    let new = take_over(&tasks, "b").await.pop().expect("taken over");
    assert_eq!((new.owned.id.as_str(), new.lost), (id.as_str(), 1));
    assert_eq!(new.owned.generation, old.owned.generation + 1);
    assert!(matches!(
        tasks.finish(&old.owned, &End::Done).await,
        Err(TaskError::Lost)
    ));
    tasks.let_go(&old.owned, true).await.expect("let go");
    let held: Vec<Owned> = tasks
        .beat("b")
        .await
        .expect("beat")
        .into_iter()
        .map(|b| b.owned)
        .collect();
    assert_eq!(held, std::slice::from_ref(&new.owned));
    assert_eq!(
        tasks.finish(&new.owned, &End::Done).await.expect("finish"),
        State::Done
    );
}

#[tokio::test]
async fn a_task_let_go_at_shutdown_does_not_count_as_lost() {
    let tasks = Tasks::new(db().await);
    tasks.queue(&background("w1")).await.expect("queue");
    let task = one(&tasks, "a").await;
    tasks.let_go(&task.owned, false).await.expect("let go");
    let task = take_over(&tasks, "b").await.pop().expect("at once");
    assert_eq!(task.lost, 0);
    tasks.let_go(&task.owned, true).await.expect("let go");
    let task = take_over(&tasks, "c").await.pop().expect("at once");
    assert_eq!(task.lost, 1);
}

#[tokio::test]
async fn stop_and_finish_agree_on_who_was_first() {
    let tasks = Tasks::new(db().await);
    for _ in 0..3 {
        tasks.queue(&background("w1")).await.expect("queue");
    }
    let (first, second) = (one(&tasks, "a").await, one(&tasks, "a").await);

    let stop = tasks.stop("w1", &first.owned.id).await.expect("stop");
    assert_eq!(stop, Stopping::Asked);
    assert!(
        tasks
            .beat("a")
            .await
            .expect("beat")
            .iter()
            .any(|b| b.owned == first.owned && b.stop)
    );
    let ended = tasks.finish(&first.owned, &End::Done).await;
    assert_eq!(ended.expect("finish"), State::Stopped);

    let ended = tasks.finish(&second.owned, &End::Done).await;
    assert_eq!(ended.expect("finish"), State::Done);
    let stop = tasks.stop("w1", &second.owned.id).await.expect("stop");
    assert_eq!(stop, Stopping::Over);

    // One that waits never starts, and another workspace's is not there.
    let id = tasks.queue(&background("w2")).await.expect("queue");
    assert_eq!(
        tasks.stop("w1", &id).await.expect("stop"),
        Stopping::Unknown
    );
    assert_eq!(
        tasks.stop("w2", &id).await.expect("stop"),
        Stopping::Stopped
    );
    let got = tasks.take("a", Lane::Background, "w2", 5).await;
    assert!(got.expect("take").is_empty());
}

#[tokio::test]
async fn a_task_that_needs_a_person_stays_with_their_sign_in() {
    let database = db().await;
    let tasks = Tasks::new(database.clone());
    let chat = NewTask {
        line: Some("session"),
        person: Some(("ana", "a")),
        ..background("w1")
    };
    tasks.beat("a").await.expect("beat");
    let id = tasks.queue(&chat).await.expect("queue");
    assert!(take(&tasks, "b", 5).await.is_empty());
    assert_eq!(one(&tasks, "a").await.person, "ana");

    // Their server is lost. Nobody else goes on without them, and only they can bring it to another server.
    freeze(&database).await;
    assert!(take_over(&tasks, "b").await.is_empty());
    tasks.come_back("session", "bo", "b").await.expect("bind");
    assert!(take_over(&tasks, "b").await.is_empty());
    tasks.come_back("session", "ana", "b").await.expect("bind");
    let task = take_over(&tasks, "b").await.pop().expect("with ana");
    assert_eq!(task.owned.id, id);

    // This time they do not come back.
    freeze(&database).await;
    let found = tasks.take_abandoned("c").await.expect("abandoned");
    assert_eq!(found.len(), 1);
    assert_eq!(
        (&found[0].0.owned.id, found[0].1),
        (&id, Abandoned::NobodyBack)
    );
}

#[tokio::test]
async fn a_person_is_told_when_no_place_comes_free() {
    let database = db().await;
    let tasks = Tasks::new(database.clone());
    let chat = |line| NewTask {
        kind: Kind::Agent,
        line: Some(line),
        lane: Lane::Chat,
        person: Some(("ana", "a")),
        ..background("w1")
    };
    tasks.beat("a").await.expect("beat");
    tasks.queue(&chat("one")).await.expect("queue");
    let running = tasks.take("a", Lane::Chat, "w1", 1).await.expect("take");
    // A second message in the chat that runs waits for its answer, not for a place.
    tasks.queue(&chat("one")).await.expect("queue");
    let waits = tasks.queue(&chat("two")).await.expect("queue");
    assert!(
        tasks
            .take_abandoned("a")
            .await
            .expect("abandoned")
            .is_empty()
    );

    run_sql(
        &database,
        "UPDATE tasks SET due_ms = due_ms - 61000 WHERE state = 'queued'",
    )
    .await;
    let found = tasks.take_abandoned("a").await.expect("abandoned");
    assert_eq!(found.len(), 1);
    assert_eq!(
        (&found[0].0.owned.id, found[0].1),
        (&waits, Abandoned::NoPlace)
    );

    // When the answer is there, the second message starts waiting for a place from that moment.
    let ended = tasks.finish(&running[0].owned, &End::Done).await;
    assert_eq!(ended.expect("finish"), State::Done);
    assert!(
        tasks
            .take_abandoned("a")
            .await
            .expect("abandoned")
            .is_empty()
    );
}
