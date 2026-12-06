//! Many changes at once in one workspace. `SQLite` takes one writer at a time and would hide a race, so these mean most against a real
//! `PostgreSQL` (`LOAMZ_TEST_POSTGRES`).
#![allow(clippy::expect_used)]

use loamz_agents_stores::{
    Agents, Audit, BudgetWindow, Budgets, Busy, Db, NewVersion, RunAgent, Saved, Threads,
};

async fn db() -> Db {
    if let Ok(url) = std::env::var("LOAMZ_TEST_POSTGRES") {
        return Db::connect_scratch(&url).await.expect("connect");
    }
    let dir = std::env::temp_dir().join(format!("loamz-agents-concurrent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let file = dir.join(format!("{nanos:x}.db"));
    Db::connect(&format!("sqlite:{}?mode=rwc", file.display()))
        .await
        .expect("connect")
}

const AT_ONCE: usize = 24;

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn changes_made_at_once_all_happen_and_the_audit_chain_stays_whole() {
    let database = db().await;
    let agents = Agents::new(database.clone());
    let made: Vec<_> = (0..AT_ONCE)
        .map(|i| {
            let agents = agents.clone();
            tokio::spawn(async move {
                let first = NewVersion {
                    instructions: "x",
                    tools: &[],
                    catalogs: &[],
                    knowledge: &[],
                    skills: &[],
                };
                agents.create("w1", "ana", &format!("a{i}"), &first).await
            })
        })
        .collect();
    for one in made {
        one.await.expect("task").expect("every change happens");
    }
    let audit = Audit::new(database);
    assert_eq!(audit.verify("w1").await.expect("verify"), None);
    assert_eq!(audit.list("w1", 0, 500).await.expect("list").len(), AT_ONCE);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn a_thread_takes_one_run_however_many_ask_at_once() {
    let threads = Threads::new(db().await);
    let thread = threads.create("w1", "ana", "", "").await.expect("thread");
    let asked: Vec<_> = (0..AT_ONCE)
        .map(|_| {
            let (threads, id) = (threads.clone(), thread.id.clone());
            tokio::spawn(async move {
                threads
                    .begin_run("w1", "ana", &id, "hi", "m", &RunAgent::default())
                    .await
            })
        })
        .collect();
    let mut started = 0;
    for one in asked {
        match one.await.expect("task").expect("no database error") {
            Ok(_) => started += 1,
            Err(why) => assert_eq!(why, Busy::Running),
        }
    }
    assert_eq!(started, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn runs_asked_for_at_once_cannot_together_pass_the_budget() {
    let database = db().await;
    Budgets::new(database.clone())
        .set("w1", "ana", BudgetWindow::FiveHours, Some(3000))
        .await
        .expect("budget");
    let threads = Threads::new(database).reserving(1000);
    let mut ids = vec![];
    for _ in 0..AT_ONCE {
        ids.push(
            threads
                .create("w1", "ana", "", "")
                .await
                .expect("thread")
                .id,
        );
    }
    let asked: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let threads = threads.clone();
            tokio::spawn(async move {
                threads
                    .begin_run("w1", "ana", &id, "hi", "m", &RunAgent::default())
                    .await
            })
        })
        .collect();
    let mut started = 0;
    for one in asked {
        match one.await.expect("task").expect("no database error") {
            Ok(_) => started += 1,
            Err(why) => assert_eq!(why, Busy::OverBudget(BudgetWindow::FiveHours)),
        }
    }
    assert_eq!(started, 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn one_name_is_taken_once_and_versions_saved_at_once_each_get_a_number() {
    let agents = Agents::new(db().await);
    let asked: Vec<_> = (0..AT_ONCE)
        .map(|_| {
            let agents = agents.clone();
            tokio::spawn(async move {
                let first = NewVersion {
                    instructions: "x",
                    tools: &[],
                    catalogs: &[],
                    knowledge: &[],
                    skills: &[],
                };
                agents.create("w1", "ana", "same", &first).await
            })
        })
        .collect();
    let mut made = vec![];
    for one in asked {
        if let Saved::Done(agent) = one.await.expect("task").expect("no database error") {
            made.push(agent);
        }
    }
    assert_eq!(made.len(), 1);
    // Everyone saves from the same look at the agent.
    let agent = made.remove(0);
    let mut saved = vec![];
    let mut tasks = vec![];
    for _ in 0..AT_ONCE {
        let (agents, agent) = (agents.clone(), agent.clone());
        tasks.push(tokio::spawn(async move {
            let next = NewVersion {
                instructions: "y",
                tools: &[],
                catalogs: &[],
                knowledge: &[],
                skills: &[],
            };
            agents.add_version(&agent, &next, "ana").await
        }));
    }
    for task in tasks {
        saved.push(task.await.expect("task").expect("every version is saved"));
    }
    saved.sort_unstable();
    let wanted: Vec<i64> = (2..).take(AT_ONCE).collect();
    assert_eq!(saved, wanted);
}
