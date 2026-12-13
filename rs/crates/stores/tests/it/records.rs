//! Agents and the audit trail on a real database.
#![allow(
    clippy::expect_used,
    clippy::type_complexity,
    clippy::unnecessary_wraps,
    clippy::must_use_candidate,
    clippy::doc_markdown,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::unnecessary_literal_bound
)]

use crate::db;
use loamz_agents_stores::{Agents, Audit, ConnectionParts, NewVersion, Saved};

fn definition<'a>(
    instructions: &'a str,
    tools: &'a [String],
    connections: &'a ConnectionParts,
) -> NewVersion<'a> {
    NewVersion {
        instructions,
        tools,
        connections,
        knowledge: &[],
        skills: &[],
    }
}

#[tokio::test]
async fn an_agent_has_versions_that_never_change_and_one_is_published() {
    let agents = Agents::new(db().await);
    let none = ConnectionParts::new();
    let tools = vec!["loamz-data.query".to_owned()];
    let Saved::Done(agent) = agents
        .create("w1", "ana", "analyst", &definition("v1", &tools, &none))
        .await
        .expect("create")
    else {
        panic!("taken")
    };
    assert_eq!((agent.latest_version, agent.published_version), (1, 0));
    // Not published: another person does not see it.
    assert!(agents.list("w1", "bob").await.expect("list").is_empty());
    assert_eq!(agents.list("w1", "ana").await.expect("list").len(), 1);
    let v2 = agents
        .add_version(&agent, &definition("v2", &tools, &none), "ana")
        .await
        .expect("v2");
    assert_eq!(v2, 2);
    agents.publish(&agent, 1, "ana").await.expect("publish");
    assert_eq!(
        agents.list("w1", "bob").await.expect("list").len(),
        1,
        "published: the workspace sees it"
    );
    assert_eq!(
        agents
            .version(&agent.id, 1)
            .await
            .expect("v")
            .expect("some")
            .instructions,
        "v1"
    );
    assert_eq!(
        agents
            .version(&agent.id, 2)
            .await
            .expect("v")
            .expect("some")
            .tools,
        tools
    );
    assert_eq!(agents.versions(&agent.id).await.expect("vs").len(), 2);
    agents.publish(&agent, 0, "ana").await.expect("unpublish");
    assert!(agents.list("w1", "bob").await.expect("list").is_empty());
}

#[tokio::test]
async fn a_name_is_taken_once_per_workspace_and_agents_do_not_cross_workspaces() {
    let agents = Agents::new(db().await);
    let none = ConnectionParts::new();
    let made = agents
        .create("w1", "ana", "analyst", &definition("x", &[], &none))
        .await
        .expect("create");
    assert!(matches!(made, Saved::Done(_)));
    assert_eq!(
        agents
            .create("w1", "bob", "analyst", &definition("x", &[], &none))
            .await
            .expect("create"),
        Saved::NameTaken
    );
    let Saved::Done(other) = agents
        .create("w2", "bob", "analyst", &definition("x", &[], &none))
        .await
        .expect("create")
    else {
        panic!("taken")
    };
    assert!(
        agents.get("w1", &other.id).await.expect("get").is_none(),
        "a workspace cannot reach another's agent by id"
    );
}

#[tokio::test]
async fn every_change_is_in_the_audit_chain_and_a_changed_entry_shows() {
    let database = db().await;
    let (agents, audit) = (Agents::new(database.clone()), Audit::new(database.clone()));
    let none = ConnectionParts::new();
    let Saved::Done(agent) = agents
        .create("w1", "ana", "a", &definition("x", &[], &none))
        .await
        .expect("create")
    else {
        panic!("taken")
    };
    agents
        .add_version(&agent, &definition("y", &[], &none), "ana")
        .await
        .expect("v2");
    agents.publish(&agent, 2, "ana").await.expect("publish");
    agents.delete(&agent, "ana").await.expect("delete");
    let entries = audit.list("w1", 0, 100).await.expect("list");
    assert_eq!(
        entries
            .iter()
            .map(|e| e.action.as_str())
            .collect::<Vec<_>>(),
        [
            "agent.create",
            "agent.version",
            "agent.publish",
            "agent.delete"
        ]
    );
    assert!(entries.iter().all(|e| e.actor == "ana"));
    assert_eq!(audit.verify("w1").await.expect("verify"), None);
    assert!(
        audit.list("w2", 0, 100).await.expect("list").is_empty(),
        "another workspace has its own chain"
    );
    sqlx::query("UPDATE audit SET actor = 'mallory' WHERE workspace = 'w1' AND seq = 3")
        .execute(database.pool())
        .await
        .expect("tamper");
    assert_eq!(audit.verify("w1").await.expect("verify"), Some(3));
}
