//! Many changes at once in one workspace. `SQLite` takes one writer at a time and would hide a race, so these mean most against a real
//! `PostgreSQL` (`LOAMZ_TEST_POSTGRES`).
#![allow(clippy::expect_used)]

use crate::db;
use loamz_agents_stores::{Agents, Audit, ConnectionParts, NewVersion, Saved};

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
                    connections: &ConnectionParts::new(),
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
async fn one_name_is_taken_once_and_versions_saved_at_once_each_get_a_number() {
    let agents = Agents::new(db().await);
    let asked: Vec<_> = (0..AT_ONCE)
        .map(|_| {
            let agents = agents.clone();
            tokio::spawn(async move {
                let first = NewVersion {
                    instructions: "x",
                    tools: &[],
                    connections: &ConnectionParts::new(),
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
                connections: &ConnectionParts::new(),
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
