//! A person's conversations: what they see of one, what nobody else sees, what is left when it is gone, and those of before.
#![allow(clippy::expect_used)]

use std::time::Duration;

use loamz_agents_kernel::Cause;
use loamz_agents_stores::{
    Audit, BudgetWindow, Budgets, Db, Deletion, Doing, Eraser, Erasure, SessionKind, Sessions,
    Tasks,
};
use sqlx::{AnyPool, migrate::Migrator};
use tokio::time::sleep;

use crate::{
    db,
    stage::{Reply, Script, Stage, newest, text},
    tasks::run_sql,
};

fn talks() -> Script {
    Script::new(|r| match newest(r).text.as_str() {
        "talk" => Reply::Hangs("so far"),
        other => text(format!("to {other}")),
    })
}

async fn used(stage: &Stage) -> i64 {
    let usage = Budgets::new(stage.db.clone()).usage("w1").await;
    usage.expect("usage")[0].used
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conversation_says_what_it_is_doing_and_shows_what_is_not_read_yet() {
    let stage = Stage::new(talks()).await;
    let chat = stage.chat().await;
    let talk = async || stage.sessions.talk("w1", &chat).await.expect("talk");
    assert_eq!(talk().await.doing, Doing::Nothing);
    stage.say(&chat, "m1", "talk").await;
    while talk().await.doing != Doing::Working || !talk().await.unread.is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    stage.say(&chat, "m2", "more").await;
    let seen = talk().await;
    let sent = seen.unread[0].id.clone();
    assert_eq!((seen.said.len(), seen.unread.len()), (1, 1));
    assert_eq!(
        stage.sessions.delete("w1", "ana", &chat).await.expect("db"),
        Deletion::Busy
    );
    stage.rest(&chat).await;
    let seen = talk().await;
    assert_eq!(seen.doing, Doing::Nothing);
    assert!(seen.said.iter().any(|entry| entry.id == sent));
    assert!(seen.unread.is_empty());
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nobody_else_reaches_a_conversation_and_deleting_it_gives_no_budget_back() {
    let stage = Stage::new(talks()).await;
    let chat = stage.chat().await;
    stage.say(&chat, "m1", "hi").await;
    stage.rest(&chat).await;
    let sessions = &stage.sessions;
    for (workspace, who) in [("w1", "bo"), ("w2", "ana")] {
        let found = sessions.chat(workspace, who, &chat).await.expect("db");
        assert_eq!(found, None);
        assert!(
            !sessions
                .rename(workspace, who, &chat, "x")
                .await
                .expect("db")
        );
        let deleted = sessions.delete(workspace, who, &chat).await.expect("db");
        assert_eq!(deleted, Deletion::NotFound);
    }
    assert!(
        sessions
            .rename("w1", "ana", &chat, "Plans")
            .await
            .expect("db")
    );
    let mine = sessions.list("w1", SessionKind::Chat, Some("ana")).await;
    assert_eq!(mine.expect("list")[0].title, "Plans");
    let spent = used(&stage).await;
    assert!(spent > 0);
    let deleted = sessions.delete("w1", "ana", &chat).await.expect("db");
    assert_eq!(deleted, Deletion::Done);
    assert_eq!(sessions.chat("w1", "ana", &chat).await.expect("db"), None);
    assert!(stage.said(&chat).await.is_empty());
    assert_eq!(used(&stage).await, spent);
    let chain = Audit::new(stage.db.clone()).verify("w1").await;
    assert_eq!(chain.expect("verify"), None);
    stage.runtime.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn erasing_a_person_stops_their_conversations_and_takes_them_away() {
    let stage = Stage::new(talks()).await;
    let chat = stage.chat().await;
    stage.say(&chat, "m1", "talk").await;
    while stage.said(&chat).await.is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    let people = Eraser::new(stage.db.clone());
    let erase = async || people.erase("w1", "ana", "admin").await.expect("db");
    assert_eq!(erase().await, Erasure::Busy);
    stage.rest(&chat).await;
    let Erasure::Done(erased) = erase().await else {
        panic!("nothing runs any more")
    };
    assert_eq!(erased.conversations, 1);
    assert!(stage.said(&chat).await.is_empty());
    let named = "SELECT COUNT(*) FROM tasks WHERE person = 'ana'";
    let left: i64 = sqlx::query_scalar(named)
        .fetch_one(stage.db.pool())
        .await
        .expect("sql");
    assert_eq!(left, 0);
    stage.runtime.close().await;
}

#[tokio::test]
async fn a_conversation_is_worked_on_at_one_server_until_that_one_is_gone() {
    let database = db().await;
    let sessions = Sessions::new(database.clone());
    let chat = sessions
        .create(&loamz_agents_stores::NewSession {
            workspace: "w1",
            agent: "",
            key: None,
            kind: SessionKind::Chat,
            owner: "ana",
            title: "",
            version: 0,
        })
        .await
        .expect("session");
    let there = "http://one:8001";
    let up = Tasks::new(database.clone()).at(there.into());
    loamz_agents_runtime::TaskStore::beat(&up, "one")
        .await
        .expect("beat");
    let home = async |here, take| sessions.home(&chat, "ana", here, take).await.expect("db");
    assert_eq!(home("one", false).await, None);
    assert_eq!(home("two", false).await.as_deref(), Some(there));
    // It says goodbye, and the next one who is asked takes over.
    loamz_agents_runtime::TaskStore::leave(&up, "one")
        .await
        .expect("leave");
    assert_eq!(home("two", false).await, None);
    run_sql(
        &database,
        "INSERT INTO servers (id, seen_ms, address) VALUES ('two', 9000000000000, 'http://two')",
    )
    .await;
    assert_eq!(home("one", false).await.as_deref(), Some("http://two"));
    assert_eq!(home("one", true).await, None, "it could not be reached");
    assert_eq!(home("one", false).await, None);
}

/// A database as it was before migration `version`, and its address.
pub(crate) async fn before(version: i64) -> (String, AnyPool) {
    let name = uuid::Uuid::new_v4().simple().to_string();
    let url = if let Ok(url) = std::env::var("LOAMZ_TEST_POSTGRES") {
        let admin = Db::connect(&url).await.expect("connect");
        let schema = format!("CREATE SCHEMA m{name}");
        sqlx::query(sqlx::AssertSqlSafe(schema))
            .execute(admin.pool())
            .await
            .expect("schema");
        format!("{url}?options=-csearch_path%3Dm{name}")
    } else {
        sqlx::any::install_default_drivers();
        let file = std::env::temp_dir().join(format!("loamz-agents-before-{name}.db"));
        format!("sqlite:{}?mode=rwc", file.display())
    };
    let pool = sqlx::any::AnyPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .expect("connect");
    let all = sqlx::migrate!("./migrations");
    let old = Migrator {
        migrations: all
            .migrations
            .iter()
            .filter(|m| m.version < version)
            .cloned()
            .collect(),
        ..Migrator::DEFAULT
    };
    old.run(&pool).await.expect("migrate");
    (url, pool)
}

#[tokio::test]
async fn conversations_of_before_are_kept() {
    let (url, pool) = before(22).await;
    for sql in [
        "INSERT INTO threads (id, workspace, owner, title, created_ms, updated_ms, agent_id) VALUES ('t1', 'w1', 'ana', 'Hello', 1, 2, 'a1'), ('t2', 'w1', 'erased', '', 1, 2, '')",
        "INSERT INTO runs (id, thread_id, state, model, input_tokens, output_tokens, failure, started_ms, finished_ms) VALUES ('r1', 't1', 'completed', 'm', 100, 10, '', 300001, 300002), ('r2', 't1', 'failed', 'm', 0, 0, 'stopped', 300003, 300004), ('r3', 't1', 'running', 'm', 0, 0, '', 900000, 0), ('r4', 't2', 'completed', 'm', 5, 5, '', 300005, 300006)",
        r#"INSERT INTO messages (id, thread_id, seq, role, body, run_id, created_ms, calls, call_id, failed, files) VALUES ('m1', 't1', 1, 'user', 'hi', 'r1', 5, '[]', '', 0, '[{"path":"a.png"}]'), ('m2', 't1', 2, 'assistant', 'hello', 'r1', 6, '[]', '', 0, '[]')"#,
        "INSERT INTO run_events (run_id, seq, kind, data, created_ms) VALUES ('r1', 1, 'run.started', '{}', 5)",
    ] {
        sqlx::query(sql).execute(&pool).await.expect(sql);
    }
    pool.close().await;
    let database = Db::connect(&url).await.expect("migrate");
    let sessions = Sessions::new(database.clone());
    let mine = sessions.list("w1", SessionKind::Chat, None).await;
    let mine = mine.expect("list");
    assert_eq!(mine.len(), 1);
    assert_eq!(
        (mine[0].title.as_str(), mine[0].agent.as_str()),
        ("Hello", "a1")
    );
    let talk = sessions.talk("w1", "t1").await.expect("talk");
    assert_eq!(talk.said[0].files[0].path, "a.png");
    assert_eq!(
        talk.said.iter().map(|e| e.cause).collect::<Vec<_>>(),
        [Cause::Message, Cause::Agent]
    );
    assert_eq!(
        talk.doing,
        Doing::Failed("the server stopped before it finished".into())
    );
    let states: Vec<(String,)> = sqlx::query_as("SELECT state FROM tasks ORDER BY id")
        .fetch_all(database.pool())
        .await
        .expect("sql");
    let states: Vec<&str> = states.iter().map(|(state,)| state.as_str()).collect();
    assert_eq!(states, ["done", "stopped", "failed", "done"]);
    let tokens: (i64, i64) =
        sqlx::query_as("SELECT slot_ms, input_tokens + output_tokens FROM token_usage WHERE workspace = 'w1' ORDER BY slot_ms")
            .fetch_one(database.pool())
            .await
            .expect("sql");
    assert_eq!(tokens, (300_000, 120));
    let budget = Budgets::new(database).usage("w1").await.expect("usage");
    assert_eq!(budget[2].window, BudgetWindow::Month);
}
