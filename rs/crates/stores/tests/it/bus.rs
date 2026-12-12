//! Messages on a real database: topics reach their listeners only, a message is handled by one claimer, and one that was lost comes back.
#![allow(clippy::expect_used)]

use loamz_agents_kernel::{Actor, Topic};
use loamz_agents_stores::{Audit, Bus, Db, MAX_TRIES};

async fn db() -> Db {
    if let Ok(url) = std::env::var("LOAMZ_TEST_POSTGRES") {
        return Db::connect_scratch(&url).await.expect("connect");
    }
    let dir = std::env::temp_dir().join(format!("loamz-agents-bus-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    // Tests run at once and two can read the same time from the clock, so the name is random.
    let file = dir.join(format!("{}.db", uuid::Uuid::new_v4()));
    Db::connect(&format!("sqlite:{}?mode=rwc", file.display()))
        .await
        .expect("connect")
}

fn actor(kind: &str, key: &str) -> Actor {
    Actor::new(kind, key).expect("actor")
}

fn topic(name: &str) -> Topic {
    Topic::new(name).expect("topic")
}

#[tokio::test]
async fn publishing_reaches_the_listeners_of_that_topic_in_that_workspace_and_is_audited() {
    let db = db().await;
    let bus = Bus::new(db.clone());
    let (a, b) = (actor("workflow", "a"), actor("workflow", "b"));
    bus.set_subscriptions("w1", &a, &[topic("orders"), topic("alerts")], "ana")
        .await
        .expect("a");
    bus.set_subscriptions("w1", &b, &[topic("alerts")], "ana")
        .await
        .expect("b");
    bus.set_subscriptions("w2", &actor("workflow", "z"), &[topic("orders")], "bob")
        .await
        .expect("z");
    assert_eq!(
        bus.subscriptions("w1", &a).await.expect("list"),
        ["alerts", "orders"]
    );

    assert_eq!(
        bus.publish(
            "w1",
            &topic("orders"),
            "user/ana",
            "order.created",
            "{\"n\":1}"
        )
        .await
        .expect("publish"),
        1
    );
    assert_eq!(
        bus.publish("w1", &topic("alerts"), "user/ana", "alert", "{}")
            .await
            .expect("publish"),
        2
    );
    assert_eq!(
        bus.publish("w1", &topic("nobody"), "user/ana", "x", "{}")
            .await
            .expect("publish"),
        0
    );
    // Setting the list again replaces it.
    bus.set_subscriptions("w1", &a, &[topic("orders")], "ana")
        .await
        .expect("replace");
    assert_eq!(bus.subscriptions("w1", &a).await.expect("list"), ["orders"]);

    let trail = Audit::new(db).list("w1", 0, 50).await.expect("audit");
    let actions: Vec<_> = trail.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "subscriptions.set",
            "subscriptions.set",
            "topic.publish",
            "topic.publish",
            "topic.publish",
            "subscriptions.set"
        ]
    );
}

#[tokio::test]
async fn a_message_is_handled_by_one_claimer_in_order_and_kept_once_done() {
    let bus = Bus::new(db().await);
    let a = actor("workflow", "a");
    let first = bus
        .send("w1", &a, "user/ana", "one", "{}")
        .await
        .expect("send");
    bus.send("w1", &a, "user/ana", "two", "{}")
        .await
        .expect("send");
    bus.send("w1", &actor("agent", "x"), "user/ana", "other kind", "{}")
        .await
        .expect("send");

    let got = bus
        .claim("workflow", 60_000)
        .await
        .expect("claim")
        .expect("a message");
    assert_eq!(
        (got.id.as_str(), got.kind.as_str(), got.attempt),
        (first.as_str(), "one", 1)
    );
    assert_eq!(got.to, a);
    let next = bus
        .claim("workflow", 60_000)
        .await
        .expect("claim")
        .expect("the second");
    assert_eq!(next.kind, "two");
    // Both are held: nothing else of this kind is waiting.
    assert!(
        bus.claim("workflow", 60_000)
            .await
            .expect("claim")
            .is_none()
    );
    bus.finish(&got.id, Ok(())).await.expect("done");
    bus.finish(&next.id, Ok(())).await.expect("done");
    assert_eq!(
        bus.counts("workflow").await.expect("counts"),
        [("done".to_owned(), 2)]
    );
    // The other kind was never touched.
    assert_eq!(
        bus.counts("agent").await.expect("counts"),
        [("pending".to_owned(), 1)]
    );
}

#[tokio::test]
async fn a_message_whose_handler_was_lost_comes_back_and_is_given_up_on_after_its_tries() {
    let bus = Bus::new(db().await);
    bus.send("w1", &actor("workflow", "a"), "user/ana", "lost", "{}")
        .await
        .expect("send");
    for attempt in 1..=MAX_TRIES {
        // A lease that is already over stands for a server that died holding it.
        let got = bus
            .claim("workflow", -1)
            .await
            .expect("claim")
            .expect("back again");
        assert_eq!(got.attempt, attempt);
    }
    assert!(
        bus.claim("workflow", 60_000)
            .await
            .expect("claim")
            .is_none()
    );
    assert_eq!(
        bus.counts("workflow").await.expect("counts"),
        [("dead".to_owned(), 1)]
    );
}

#[tokio::test]
async fn a_failed_message_is_tried_again_until_its_tries_are_used() {
    let bus = Bus::new(db().await);
    bus.send("w1", &actor("workflow", "a"), "user/ana", "flaky", "{}")
        .await
        .expect("send");
    for _ in 1..MAX_TRIES {
        let got = bus
            .claim("workflow", 60_000)
            .await
            .expect("claim")
            .expect("again");
        bus.finish(&got.id, Err("not now")).await.expect("fail");
    }
    let last = bus
        .claim("workflow", 60_000)
        .await
        .expect("claim")
        .expect("last try");
    bus.finish(&last.id, Err("still not")).await.expect("fail");
    assert!(
        bus.claim("workflow", 60_000)
            .await
            .expect("claim")
            .is_none()
    );
    assert_eq!(
        bus.counts("workflow").await.expect("counts"),
        [("dead".to_owned(), 1)]
    );
}

#[tokio::test]
async fn messages_sent_in_one_burst_are_claimed_in_the_order_sent() {
    let bus = Bus::new(db().await);
    let a = actor("workflow", "a");
    let mut sent = Vec::new();
    for _ in 0..40 {
        sent.push(
            bus.send("w1", &a, "user/ana", "step", "{}")
                .await
                .expect("send"),
        );
    }
    let mut claimed = Vec::new();
    while let Some(got) = bus.claim("workflow", 60_000).await.expect("claim") {
        claimed.push(got.id);
    }
    assert_eq!(claimed, sent);
}
