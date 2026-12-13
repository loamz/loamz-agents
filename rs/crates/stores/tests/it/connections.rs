//! Connections of a workspace, and reading the events of the systems they lead to.
#![allow(clippy::expect_used)]

use loamz_agents_kernel::Topic;
use loamz_agents_stores::{
    Connection, ConnectionCreated, Connections, Db, Feed, FeedPage, Item, NewConnection,
    NewTrigger, TriggerTarget, Triggers, When, Workflow, Workflows,
};

use crate::db;

const KIND: &str = "warehouse";

async fn connect(
    connections: &Connections,
    name: &str,
    address: &str,
    secret_ref: &str,
) -> ConnectionCreated {
    let id = Connections::new_id();
    let new = NewConnection {
        id: &id,
        workspace: "w1",
        kind: KIND,
        name,
        address,
        secret_ref,
        owner: "ana",
    };
    connections.create(&new).await.expect("create")
}

async fn connected(connections: &Connections, name: &str, address: &str) -> Connection {
    match connect(connections, name, address, "ref").await {
        ConnectionCreated::Done(connection) => connection,
        ConnectionCreated::NameTaken => panic!("{name} is taken"),
        ConnectionCreated::AddressTaken => panic!("{address} is taken"),
    }
}

#[tokio::test]
async fn one_system_is_connected_once_and_a_name_is_never_used_for_another_one() {
    let connections = Connections::new(db().await);
    let first = connected(&connections, "books", "https://a.test/").await;
    assert!(matches!(
        connect(&connections, "other", "https://a.test/", "").await,
        ConnectionCreated::AddressTaken
    ));
    assert!(matches!(
        connect(&connections, "books", "https://b.test/", "").await,
        ConnectionCreated::NameTaken
    ));

    // Deleted: its secret is told until it is destroyed, its address is free again, and its name is not.
    for _ in 0..2 {
        let deleted = connections.delete("w1", &first.id, false, "ana").await;
        let deleted = deleted.expect("delete").expect("its secret");
        assert_eq!(deleted.secret_ref, "ref");
    }
    let finished = connections.finish_delete("w1", &first.id).await;
    finished.expect("finish");
    let again = connections.delete("w1", &first.id, false, "ana").await;
    assert!(again.expect("delete").is_none());
    assert!(matches!(
        connect(&connections, "books", "https://b.test/", "").await,
        ConnectionCreated::NameTaken
    ));

    // A kind that a workspace has one of is always called the same.
    let second = connected(&connections, "other", "https://a.test/").await;
    let deleted = connections.delete("w1", &second.id, true, "ana").await;
    deleted.expect("delete");
    connected(&connections, "other", "https://a.test/").await;
}

#[tokio::test]
async fn a_new_secret_replaces_the_old_one_which_is_told_so_that_it_can_be_destroyed() {
    let connections = Connections::new(db().await);
    let books = connected(&connections, "books", "https://a.test/").await;
    let old = connections.replace_secret("w1", &books.id, "new", "ana");
    assert_eq!(old.await.expect("replace").as_deref(), Some("ref"));
    let kept = connections.get("w1", &books.id).await.expect("get");
    assert_eq!(kept.expect("books").secret_ref, "new");
    let elsewhere = connections.replace_secret("w2", &books.id, "x", "ana");
    assert_eq!(elsewhere.await.expect("replace"), None);
}

async fn workflow(database: &Db) -> Workflow {
    let workflows = Workflows::new(database.clone());
    let made = workflows
        .create("w1", "ana", "report", r#"{"steps":[]}"#)
        .await;
    made.expect("create").expect("the name is free")
}

#[tokio::test]
async fn a_feed_is_read_once_for_connections_somebody_waits_for() {
    let database = db().await;
    let (connections, feed) = (
        Connections::new(database.clone()),
        Feed::new(database.clone()),
    );
    let books = connected(&connections, "books", "a").await;
    let without_secret = connect(&connections, "mute", "b", "").await;
    assert!(matches!(without_secret, ConnectionCreated::Done(_)));

    let topic = Topic::new("books.sold").expect("topic");
    let topics = [topic.name()];
    let listening = || feed.listening(KIND, &topics);
    assert!(listening().await.expect("sql").is_empty(), "nobody waits");

    let workflow = workflow(&database).await;
    let trigger = NewTrigger {
        workspace: "w1",
        target: TriggerTarget::Workflow(&workflow),
        when: When::Topic(&topic),
        message: "",
        by: "ana",
    };
    let triggers = Triggers::new(database.clone());
    let added = triggers.add(&trigger).await.expect("trigger");
    assert!(added.is_ok());
    let found = listening().await.expect("sql");
    let ids: Vec<_> = found.iter().map(|found| &found.connection).collect();
    assert_eq!(ids, [&books.id]);

    // Two servers read the same page: one of them publishes it.
    feed.begin(&books.id, "1").await.expect("begin");
    let items = [Item {
        topic: topic.clone(),
        id: "e1".into(),
        body: "{}".into(),
    }];
    let page = FeedPage {
        from: "1",
        to: "2",
        items: &items,
    };
    assert!(feed.take(&found[0], &page).await.expect("take"));
    assert!(!feed.take(&found[0], &page).await.expect("take"));
    let cursor = feed.cursor(&books.id).await.expect("cursor");
    assert_eq!(cursor.as_deref(), Some("2"));

    // Without the connection nothing is read, and where reading stood is forgotten.
    let deleted = connections.delete("w1", &books.id, true, "ana").await;
    deleted.expect("delete");
    assert!(listening().await.expect("sql").is_empty());
    assert_eq!(feed.cursor(&books.id).await.expect("cursor"), None);
}
