//! A database from before workflows and imports ran on the runtime: what was under way ends, and what was set up is kept.
#![allow(clippy::expect_used)]

use loamz_agents_stores::{Agents, Approvals, Connections, Db, Imports, Triggers, Workflows};

use crate::chats::before;

#[tokio::test]
async fn work_of_the_old_engines_ends_and_what_was_set_up_is_kept() {
    let (url, pool) = before(24).await;
    for sql in [
        "INSERT INTO workflows (id, workspace, owner, name, published_version, created_ms, updated_ms) VALUES ('wf', 'w1', 'ana', 'report', 1, 1, 1)",
        r#"INSERT INTO workflow_versions (workflow_id, version, definition, created_by, created_ms) VALUES ('wf', 1, '{"steps":[]}', 'ana', 1)"#,
        "INSERT INTO workflow_runs (id, workflow_id, workflow_name, version, workspace, started_by, definition, input, state, created_ms, finished_ms) VALUES ('going', 'wf', 'report', 1, 'w1', 'bo', '{}', '{}', 'running', 5, 0), ('done', 'wf', 'report', 1, 'w1', 'bo', '{}', '{}', 'succeeded', 5, 9)",
        "INSERT INTO workflow_steps (run_id, step_id, state, output, error, attempt, lease_until, decided_by, updated_ms, tokens) VALUES ('going', 'a', 'succeeded', 'hi', '', 1, 0, '', 600100, 500), ('going', 'b', 'running', '', '', 2, 99, '', 600200, 70), ('going', 'c', 'pending', '', '', 0, 0, '', 6, 0), ('done', 'a', 'succeeded', 'ok', '', 1, 0, '', 9, 0)",
        "INSERT INTO subscriptions (workspace, topic, actor_kind, actor_key, created_by, created_ms) VALUES ('w1', 'orders', 'workflow', 'wf', 'ana', 3), ('w1', 'orders', 'workflow', 'gone', 'ana', 3)",
        "INSERT INTO sessions (id, workspace, agent, key, kind, owner, title, pinned, notes, summary, summary_to, unread, created_ms, updated_ms) VALUES ('s1', 'w1', '', 's1', 'chat', 'ana', '', '', '', '', 0, 0, 1, 1)",
        r#"INSERT INTO operations (id, session_id, seq, place, call_id, tool, arguments, tool_hash, recovery, standing, tries, updated_ms) VALUES ('o1', 's1', 1, 0, 'c1', 'pay', '{"to":"bo"}', 'h', 'ask', 'approval', 0, 1)"#,
        "INSERT INTO approvals (id, workspace, operation_id, question, state, decided_by, created_ms, decided_ms) VALUES ('q1', 'w1', 'o1', 'Run pay?', 'waiting', '', 4, 0)",
        "INSERT INTO collections (id, workspace, owner, name, created_ms) VALUES ('c1', 'w1', 'ana', 'books', 1)",
        "INSERT INTO import_jobs (id, collection_id, owner, volume, path, state, total, created_ms, heartbeat_ms) VALUES ('j1', 'c1', 'ana', 'v1', '', 'running', 3, 1, 77)",
    ] {
        sqlx::query(sql).execute(&pool).await.expect(sql);
    }
    pool.close().await;
    let database = Db::connect(&url).await.expect("migrate");
    let workflows = Workflows::new(database.clone());
    let going = workflows.run("w1", "bo", "going").await.expect("run");
    let going = going.expect("bo's run");
    assert_eq!((&*going.state, going.finished_ms), ("stopped", 5));
    let steps = workflows.steps("going").await.expect("steps");
    let states: Vec<_> = steps.iter().map(|s| s.state.as_str()).collect();
    assert_eq!(states, ["succeeded", "skipped", "skipped"]);
    let done = workflows.run("w1", "bo", "done").await.expect("run");
    assert_eq!(done.expect("bo's run").state, "succeeded");
    // What the steps used is counted where everything is counted now, in its five minutes.
    let used: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT slot_ms, input_tokens FROM token_usage WHERE workspace = 'w1' ORDER BY slot_ms",
    )
    .fetch_all(database.pool())
    .await
    .expect("sql");
    assert_eq!(used, [(600_000, 570)]);
    // The workflow still listens; a workflow that is gone does not.
    let triggers = Triggers::new(database.clone())
        .of_workflow("w1", "wf")
        .await;
    let topics: Vec<_> = triggers
        .expect("triggers")
        .into_iter()
        .map(|t| t.topic)
        .collect();
    assert_eq!(topics, ["orders"]);
    let triggers = "SELECT COUNT(*) FROM triggers";
    let count: i64 = sqlx::query_scalar(triggers)
        .fetch_one(database.pool())
        .await
        .expect("sql");
    assert_eq!(count, 1);
    // A question of a conversation still waits, for the same call.
    let waiting = Approvals::new(database.clone())
        .waiting_for("w1", "ana")
        .await;
    let waiting = waiting.expect("waiting");
    assert_eq!(waiting.len(), 1);
    let call = waiting[0].call.as_ref().expect("a call");
    assert_eq!((&*call.session, &*call.tool), ("s1", "pay"));
    assert!(waiting[0].step.is_none());
    let job = Imports::new(database).job("j1").await.expect("job");
    let job = job.expect("the job");
    assert_eq!((&*job.state, job.finished_ms), ("failed", 77));
    assert!(job.error.contains("import again"), "{}", job.error);
}

#[tokio::test]
async fn agents_keep_their_catalogs_as_parts_of_the_connection_to_loamz_data() {
    let (url, pool) = before(26).await;
    for sql in [
        "INSERT INTO agents (id, workspace, owner, name, published_version, created_ms, updated_ms) VALUES ('a1', 'w1', 'ana', 'analyst', 1, 1, 1)",
        r#"INSERT INTO agent_versions (agent_id, version, instructions, tools, catalogs, knowledge, skills, created_by, created_ms) VALUES ('a1', 1, 'x', '["query","mcp.library.query"]', '["c1","c2"]', '[]', '[]', 'ana', 1), ('a1', 2, 'x', '["web_fetch"]', '[]', '[]', '[]', 'ana', 1)"#,
        "INSERT INTO connections (id, workspace, owner, name, url, secret_ref, created_ms) VALUES ('m1', 'w1', 'ana', 'library', 'https://mcp.test/', 'ref', 1)",
    ] {
        sqlx::query(sql).execute(&pool).await.expect(sql);
    }
    pool.close().await;

    let database = Db::connect(&url).await.expect("migrate");
    let agents = Agents::new(database.clone());
    let reads_data = agents.version("a1", 1).await.expect("sql").expect("v1");
    assert_eq!(reads_data.connections["loamz-data"], ["c1", "c2"]);
    // Only the tool of Loamz Data is renamed, not one of an MCP server that is called the same.
    assert_eq!(reads_data.tools, ["loamz-data.query", "mcp.library.query"]);
    let reads_none = agents.version("a1", 2).await.expect("sql").expect("v2");
    assert!(reads_none.connections.is_empty());

    let connections = Connections::new(database).list("w1").await.expect("list");
    let library = &connections[0];
    assert_eq!(
        (&*library.kind, &*library.address, &*library.secret_ref),
        ("mcp", "https://mcp.test/", "ref")
    );
}
