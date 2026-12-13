//! Imports on a real database: every file is work of its own, the job counts them, and its end is the end of its last file.
#![allow(clippy::expect_used)]

use loamz_agents_runtime::{Lane, Task, TaskStore as _};
use loamz_agents_stores::{Db, FileOutcome, ImportFile, ImportJob, Imports, NewImport, Tasks};

use crate::{db, tasks::run_sql};

fn files(names: &[&str]) -> Vec<ImportFile> {
    let file = |name: &&str| ImportFile {
        path: (*name).to_owned(),
        size: 10,
    };
    names.iter().map(file).collect()
}

async fn begin(imports: &Imports, names: &[&str]) -> Option<ImportJob> {
    let new = NewImport {
        workspace: "w1",
        collection: "c1",
        owner: "ana",
        server: "s1",
        volume: "v1",
        path: "",
        files: &files(names),
    };
    imports.start(&new).await.expect("start")
}

async fn take(tasks: &Tasks, server: &str, limit: usize) -> Vec<Task> {
    let taken = tasks.take(server, Lane::Import, "w1", limit).await;
    taken.expect("take")
}

async fn read(imports: &Imports, id: &str) -> ImportJob {
    imports.job(id).await.expect("read").expect("a job")
}

fn path(task: &Task) -> String {
    let file: ImportFile = serde_json::from_str(&task.pinned).expect("a file");
    file.path
}

async fn collection(db: &Db) {
    run_sql(db, "INSERT INTO collections (id, workspace, owner, name, created_ms) VALUES ('c1', 'w1', 'ana', 'books', 0)").await;
}

#[tokio::test]
async fn files_are_read_side_by_side_and_a_bad_one_does_not_stop_the_others() {
    let database = db().await;
    collection(&database).await;
    let (imports, tasks) = (Imports::new(database.clone()), Tasks::new(database));
    tasks.beat("s1").await.expect("beat");
    let job = begin(&imports, &["a", "b", "c", "d"]).await.expect("free");
    assert_eq!((&*job.state, job.total, job.done), ("running", 4, 0));
    assert!(begin(&imports, &["a"]).await.is_none(), "one at a time");
    assert!(take(&tasks, "s2", 9).await.is_empty(), "ana is at s1");
    let taken = take(&tasks, "s1", 9).await;
    assert_eq!(taken.len(), 4);
    let ends = [
        FileOutcome::Indexed { unread: vec![3] },
        FileOutcome::LeftOut("no text".into()),
        FileOutcome::Unchanged { unread: vec![] },
        FileOutcome::Indexed { unread: vec![] },
    ];
    let end = |n: usize| {
        let (task, what, imports) = (taken[n].clone(), ends[n].clone(), imports.clone());
        async move {
            let saved = imports
                .finish_file(&task.owned, &task.subject, &path(&task), &what)
                .await;
            saved.expect("done");
        }
    };
    // They end at once, and none writes over what another has said.
    tokio::join!(end(0), end(1), end(2));
    let half = read(&imports, &job.id).await;
    assert_eq!((&*half.state, half.done), ("running", 3));
    end(3).await;
    let job = read(&imports, &job.id).await;
    assert_eq!((&*job.state, job.done), ("done", 4));
    assert_eq!((job.indexed, job.unchanged), (2, 1));
    let report = &job.report;
    assert_eq!((report.left_out_total, report.incomplete_total), (1, 1));
    assert_eq!(report.left_out[0].path, path(&taken[1]));
    assert_eq!(report.incomplete[0].unread_pages, [3]);
    assert!(job.finished_ms > 0 && begin(&imports, &[]).await.is_some());
}

#[tokio::test]
async fn an_import_that_cannot_go_on_ends_and_one_whose_server_is_gone_moves() {
    let database = db().await;
    collection(&database).await;
    let (imports, tasks) = (Imports::new(database.clone()), Tasks::new(database.clone()));
    tasks.beat("s1").await.expect("beat");
    let job = begin(&imports, &["a", "b", "c"]).await.expect("free");
    let first = take(&tasks, "s1", 1).await.remove(0);
    // Ana looks from another server while hers is alive: nothing moves. When it is gone, the files do.
    imports.move_to_server(&job.id, "s2").await.expect("back");
    tasks.beat("s2").await.expect("beat");
    assert!(take(&tasks, "s2", 9).await.is_empty());
    run_sql(&database, "UPDATE servers SET seen_ms = 0 WHERE id = 's1'").await;
    imports.move_to_server(&job.id, "s2").await.expect("back");
    let second = take(&tasks, "s2", 1).await.remove(0);
    let ended = FileOutcome::ImportAborted("your sign-in is over".into());
    let saved = imports
        .finish_file(&second.owned, &job.id, &path(&second), &ended)
        .await;
    saved.expect("done");
    let job = read(&imports, &job.id).await;
    assert_eq!(
        (&*job.state, &*job.error),
        ("failed", "your sign-in is over")
    );
    assert!(
        take(&tasks, "s2", 9).await.is_empty(),
        "the last never begins"
    );
    // The one under way is saved, but the job has no more to say.
    let late = FileOutcome::Indexed { unread: vec![] };
    let file = path(&first);
    let saved = imports
        .finish_file(&first.owned, &job.id, &file, &late)
        .await;
    saved.expect("its lease has not run out");
    let after = read(&imports, &job.id).await;
    assert_eq!((&*after.state, after.done), ("failed", 0));
    assert!(begin(&imports, &["a"]).await.is_some(), "it can begin anew");
}
