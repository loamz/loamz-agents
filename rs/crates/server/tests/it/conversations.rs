//! Conversations as a client has them: what is said is kept, answers come on the one stream, and only its person has any of it.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

use std::{sync::Arc, time::Duration};

use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::common::{Mode, Reply, Server, Setup, build, database, server, server_with, token};

const W: &str = "/api/v1/workspaces/w1";
const S: &str = "/api/v1/workspaces/w1/sessions";
const A: &str = "/api/v1/workspaces/w1/agents";

/// The names of the events, each once when it came several times in a row: how many pieces an answer has is up to timing.
fn names(reply: &Reply) -> Vec<String> {
    let mut names: Vec<_> = reply.events().into_iter().map(|(name, _)| name).collect();
    names.dedup();
    names
}

fn last(reply: &Reply) -> Value {
    reply.events().pop().expect("an event").1
}

/// The number of the last event.
fn last_id(reply: &Reply) -> i64 {
    let mut lines = reply.body.lines().rev();
    let id = lines.find_map(|l| l.strip_prefix("id:")).expect("an id");
    id.trim().parse().expect("a number")
}

/// Who said what, and whether the agent has read it.
fn said(chat: &Value) -> Vec<(String, String, bool)> {
    let messages = chat["messages"].as_array().expect("messages");
    let word = |m: &Value, key: &str| m[key].as_str().expect("a word").to_owned();
    messages
        .iter()
        .map(|m| (word(m, "role"), word(m, "text"), m["unread"] == true))
        .collect()
}

async fn status(
    s: &Server,
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> StatusCode {
    s.call(method, path, Some(token), body).await.status
}

async fn count(s: &Server, token: &str) -> usize {
    let list = s.call("GET", S, Some(token), None).await.json();
    list["items"].as_array().expect("items").len()
}

#[tokio::test]
async fn a_person_sees_only_their_own_conversations() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let chat = s.chat(W, &ana, json!({"title": "plans"})).await;
    assert_eq!(count(&s, &ana).await, 1);
    assert_eq!(count(&s, &bob).await, 0);
    let hi = Some(json!({"text": "hi"}));
    for (method, path, body) in [
        ("GET", chat.clone(), None),
        ("GET", format!("{chat}/live"), None),
        ("POST", format!("{chat}/messages"), hi),
        ("POST", format!("{chat}/stop"), None),
        ("PATCH", chat.clone(), Some(json!({"title": "mine now"}))),
        ("DELETE", chat.clone(), None),
        (
            "POST",
            format!("{W}/approvals/none"),
            Some(json!({"approve": true})),
        ),
    ] {
        let refused = status(&s, method, &path, &bob, body).await;
        assert_eq!(refused, StatusCode::NOT_FOUND, "{method} {path}");
    }
    // The same conversation in another workspace is not found either.
    let other = chat.replace("/w1/", "/w2/");
    for path in [other.clone(), format!("{other}/live")] {
        assert_eq!(
            status(&s, "GET", &path, &ana, None).await,
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn a_message_is_answered_on_the_stream_and_the_conversation_keeps_both() {
    let s = server(None).await;
    let ana = token("ana");
    let chat = s.chat(W, &ana, json!({})).await;
    let first = s.say(&chat, &ana, json!({"text": "hello there"})).await;
    assert_eq!(
        names(&first),
        [
            "message.taken",
            "run.started",
            "message.delta",
            "run.completed"
        ],
        "{}",
        first.body
    );
    let (_, taken) = first.events().remove(0);
    assert_eq!(taken["text"], "hello there");
    assert_eq!(last(&first)["text"], "you gave 1 messages");
    assert_eq!(last(&first)["output_tokens"], 3);
    let kept = s.read(&chat, &ana).await;
    assert_eq!(kept["title"], "hello there");
    assert_eq!(kept["state"], "idle");
    assert_eq!(
        kept["messages"][0]["id"], taken["id"],
        "it is the same message on the stream and in the conversation"
    );
    assert_eq!(
        said(&kept),
        [
            ("user".into(), "hello there".into(), false),
            ("assistant".into(), "you gave 1 messages".into(), false)
        ]
    );
    // The next message is answered with the whole conversation.
    let again = s.say(&chat, &ana, json!({"text": "and?"})).await;
    assert_eq!(last(&again)["text"], "you gave 3 messages");
}

#[tokio::test]
async fn a_bad_message_is_refused_before_anything_is_recorded() {
    let s = server(None).await;
    let ana = token("ana");
    let chat = s.chat(W, &ana, json!({})).await;
    for body in [
        json!({"text": "   "}),
        json!({"nope": 1}),
        json!("text"),
        json!({"text": "hi", "id": ""}),
        json!({"text": "hi", "id": "x".repeat(65)}),
    ] {
        let refused = s.say(&chat, &ana, body.clone()).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert!(said(&s.read(&chat, &ana).await).is_empty());
}

#[tokio::test]
async fn what_is_said_while_it_answers_waits_unread_and_is_answered_next_and_a_repeat_counts_once()
{
    let gate = Arc::new(Notify::new());
    let s = server(Some(gate.clone())).await;
    let ana = token("ana");
    let chat = s.chat(W, &ana, json!({})).await;
    let messages = format!("{chat}/messages");
    let send = async |id: &str, text: &str| {
        let body = json!({"id": id, "text": text});
        let sent = s.call("POST", &messages, Some(&ana), Some(body)).await;
        assert_eq!(sent.status, StatusCode::ACCEPTED, "{}", sent.body);
        sent.json()["id"].as_str().expect("id").to_owned()
    };
    let mut live = s.live(&chat, &ana, 0).await;
    let first = send("m1", "slow").await;
    assert_eq!(send("m1", "slow").await, first, "the same message again");
    let begun = live.until(&["message.delta"]).await;
    let second = send("m2", "and this").await;
    let now = s.read(&chat, &ana).await;
    assert_eq!(now["state"], "working");
    assert_eq!(
        said(&now),
        [
            ("user".into(), "slow".into(), false),
            ("user".into(), "and this".into(), true)
        ]
    );
    assert_eq!(now["messages"][1]["id"], *second);

    // Somebody who opens the conversation now gets what is being written, and a client that was cut off goes on where it was.
    let mut late = s
        .live(&chat, &ana, now["live"].as_i64().expect("live"))
        .await;
    let seen = late.until(&["message.delta"]).await;
    assert_eq!(
        names(&seen),
        ["run.started", "message.delta"],
        "{}",
        seen.body
    );
    let mut back = s.live(&chat, &ana, last_id(&begun)).await;
    gate.notify_one();
    gate.notify_one();
    for live in [&mut live, &mut late, &mut back] {
        let rest = live.until(&["message.taken"]).await;
        let (_, taken) = rest.events().pop().expect("taken");
        assert_eq!(taken["id"], *second);
        assert_eq!(last(&live.answer().await)["text"], "you gave 3 messages");
    }
    let kept = said(&s.read(&chat, &ana).await);
    let texts: Vec<_> = kept.iter().map(|(_, text, _)| text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "slow",
            "you gave 1 messages",
            "and this",
            "you gave 3 messages"
        ]
    );
}

#[tokio::test]
async fn an_answer_is_stopped_and_what_was_written_stays() {
    let s = server(Some(Arc::new(Notify::new()))).await;
    let ana = token("ana");
    let chat = s.chat(W, &ana, json!({})).await;
    let stop = format!("{chat}/stop");
    assert_eq!(
        status(&s, "POST", &stop, &ana, None).await,
        StatusCode::CONFLICT,
        "nothing is being answered"
    );
    let mut live = s.live(&chat, &ana, 0).await;
    let slow = Some(json!({"text": "slow"}));
    s.call("POST", &format!("{chat}/messages"), Some(&ana), slow)
        .await;
    live.until(&["message.delta"]).await;
    assert_eq!(
        status(&s, "POST", &stop, &ana, None).await,
        StatusCode::NO_CONTENT
    );
    let end = live.answer().await;
    assert_eq!(last(&end)["type"], "run.failed");
    assert_eq!(last(&end)["reason"], "stopped");
    let kept = s.read(&chat, &ana).await;
    assert_eq!(kept["state"], "idle", "who stopped it knows");
    assert_eq!(
        said(&kept)[1],
        ("assistant".into(), "you gave ".into(), false)
    );
    assert_eq!(
        status(&s, "POST", &stop, &ana, None).await,
        StatusCode::CONFLICT
    );
}

fn definition() -> Value {
    json!({"name": "analyst", "instructions": "You answer questions about sales.", "tools": ["loamz-data.query"], "connections": {"loamz-data": ["c1"]}})
}

/// Publishes an agent of ana's.
async fn published(s: &Server, body: Value) -> Value {
    let ana = token("ana");
    let made = s.call("POST", A, Some(&ana), Some(body)).await.json();
    let agent = made["id"].as_str().expect("id");
    let first = Some(json!({"version": 1}));
    let publish = format!("{A}/{agent}/publish");
    assert_eq!(
        status(s, "POST", &publish, &ana, first).await,
        StatusCode::NO_CONTENT
    );
    made["id"].clone()
}

#[tokio::test]
async fn an_agent_with_the_data_tool_reads_as_the_person_inside_its_catalogs_and_the_conversation_keeps_what_the_tool_said()
 {
    let s = server_with(None, Mode::QueriesThenSays).await;
    let bob = token("bob");
    let agent = published(&s, definition()).await;
    let chat = s.chat(W, &bob, json!({"agent_id": agent})).await;
    let r = s.say(&chat, &bob, json!({"text": "how many sales?"})).await;
    assert_eq!(
        names(&r),
        [
            "message.taken",
            "run.started",
            "tool.started",
            "tool.finished",
            "message.delta",
            "run.completed"
        ],
        "{}",
        r.body
    );
    let finished = &r.events()[3].1;
    assert_eq!(
        (&finished["name"], &finished["ok"]),
        (&json!("loamz-data.query"), &json!(true))
    );
    assert!(finished["output"].as_str().expect("output").contains("42"));
    // Data was asked with the exchanged token of the person and narrowed to the agent's catalog.
    let seen = s.seen.lock().expect("lock").clone();
    let asked = seen.iter().find(|c| c.path == "/sql/statements");
    let asked = asked.expect("a statement");
    assert!(asked.authorization.starts_with("Bearer dt:"), "{asked:?}");
    assert_eq!(asked.catalogs.as_deref(), Some("c1"));
    // The agent's instructions reached the model as the system message, and the tools were offered.
    let first = s.requests.lock().expect("lock")[0].clone();
    assert_eq!(first.messages[0].text, "You answer questions about sales.");
    let offered: Vec<_> = first.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(offered, ["loamz-data.query"]);
    // The conversation keeps the call and its answer, in order, but not the instructions.
    let kept = s.read(&chat, &bob).await;
    let roles: Vec<_> = said(&kept).into_iter().map(|(role, ..)| role).collect();
    assert_eq!(roles, ["user", "assistant", "tool", "assistant"]);
    assert_eq!(kept["messages"][1]["calls"][0]["name"], "loamz-data.query");
    assert_eq!(kept["messages"][2]["call_id"], "call_1");
}

#[tokio::test]
async fn an_agent_with_no_catalogs_is_narrowed_to_nothing() {
    let s = server_with(None, Mode::QueriesThenSays).await;
    let mut none = definition();
    none["connections"] = json!({});
    let agent = published(&s, none).await;
    s.ask(W, &token("bob"), &agent, "go").await;
    let seen = s.seen.lock().expect("lock").clone();
    let asked = seen.iter().find(|c| c.path == "/sql/statements");
    assert_eq!(
        asked.expect("a statement").catalogs.as_deref(),
        Some(""),
        "an empty narrowing means none; the header is always sent"
    );
}

#[tokio::test]
async fn an_unpublished_agent_can_be_tried_by_its_maker_only_and_a_deleted_one_ends_the_conversation()
 {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let made = s
        .call("POST", A, Some(&ana), Some(definition()))
        .await
        .json();
    let with = json!({"agent_id": made["id"]});
    assert_eq!(
        status(&s, "POST", S, &bob, Some(with.clone())).await,
        StatusCode::NOT_FOUND
    );
    let chat = s.chat(W, &ana, with).await;
    let agent = format!("{A}/{}", made["id"].as_str().expect("id"));
    assert_eq!(
        status(&s, "DELETE", &agent, &ana, None).await,
        StatusCode::NO_CONTENT
    );
    let refused = s.say(&chat, &ana, json!({"text": "hi"})).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_conversation_is_renamed_and_deleted_by_its_person_and_deleting_gives_no_budget_back() {
    let s = server(None).await;
    let ana = token("ana");
    let chat = s.chat(W, &ana, json!({"title": "plans"})).await;
    s.say(&chat, &ana, json!({"text": "hello"})).await;
    let used = async || {
        let budget = s
            .call("GET", &format!("{W}/budget"), Some(&ana), None)
            .await;
        budget.json()["windows"].clone()
    };
    let spent = used().await;
    assert!(spent[0]["used_tokens"].as_i64() > Some(0), "{spent}");

    let rename = async |title: &str| {
        let title = Some(json!({"title": title}));
        status(&s, "PATCH", &chat, &ana, title).await
    };
    for bad in ["", "   ", &"x".repeat(201)] {
        assert_eq!(rename(bad).await, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    assert_eq!(rename("  Holiday plans ").await, StatusCode::NO_CONTENT);
    let listed = s.call("GET", S, Some(&ana), None).await.json();
    assert_eq!(listed["items"][0]["title"], "Holiday plans");

    assert_eq!(
        status(&s, "DELETE", &chat, &ana, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(count(&s, &ana).await, 0);
    for method in ["GET", "DELETE"] {
        assert_eq!(
            status(&s, method, &chat, &ana, None).await,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(used().await, spent, "deleting gives no budget back");
}

#[tokio::test]
async fn a_conversation_still_being_answered_is_told_to_stop_and_deleted_when_asked_again() {
    let s = server(Some(Arc::new(Notify::new()))).await;
    let ana = token("ana");
    let chat = s.chat(W, &ana, json!({})).await;
    let mut live = s.live(&chat, &ana, 0).await;
    let slow = Some(json!({"text": "slow"}));
    s.call("POST", &format!("{chat}/messages"), Some(&ana), slow)
        .await;
    live.until(&["message.delta"]).await;
    let delete = async || status(&s, "DELETE", &chat, &ana, None).await;
    assert_eq!(delete().await, StatusCode::CONFLICT);
    assert_eq!(last(&live.answer().await)["reason"], "stopped");
    assert_eq!(delete().await, StatusCode::NO_CONTENT);
}

/// A server that others reach, on a database they share.
async fn reachable(gate: &Arc<Notify>, db: &loamz_agents_stores::Db) -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("a port");
    let address = format!("http://{}", listener.local_addr().expect("address"));
    let s = build(Setup {
        gate: Some(gate.clone()),
        db: Some(db.clone()),
        address,
        ..Setup::default()
    })
    .await;
    let router = s.router.clone();
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });
    s
}

#[tokio::test]
async fn any_server_takes_a_request_and_another_goes_on_when_one_shuts_down() {
    let (gate, db) = (Arc::new(Notify::new()), database().await);
    let (one, two) = (reachable(&gate, &db).await, reachable(&gate, &db).await);
    let ana = token("ana");
    let chat = one.chat(W, &ana, json!({})).await;
    // It is worked on at the first server; the second passes on what it is asked.
    let mut first = one.live(&chat, &ana, 0).await;
    let mut passed = two.live(&chat, &ana, 0).await;
    let slow = Some(json!({"text": "slow"}));
    let messages = format!("{chat}/messages");
    let sent = status(&two, "POST", &messages, &ana, slow).await;
    assert_eq!(sent, StatusCode::ACCEPTED);
    for live in [&mut first, &mut passed] {
        let begun = live.until(&["message.delta"]).await;
        assert_eq!(last(&begun)["text"], "you gave ");
    }
    assert_eq!(one.requests.lock().expect("lock").len(), 1);
    assert!(two.requests.lock().expect("lock").is_empty());

    one.app.runtime.close().await;
    assert!(first.ended().await, "the client has to come back");
    // It comes back at the other server, which answers now. What the first one wrote and did not save is written again.
    let now = two.read(&chat, &ana).await;
    let mut back = two
        .live(&chat, &ana, now["live"].as_i64().expect("live"))
        .await;
    gate.notify_one();
    let rest = tokio::time::timeout(Duration::from_secs(15), back.answer()).await;
    let rest = rest.expect("an answer");
    assert_eq!(names(&rest)[0], "message.reset", "{}", rest.body);
    assert_eq!(last(&rest)["text"], "you gave 1 messages", "{}", rest.body);
    assert_eq!(two.requests.lock().expect("lock").len(), 1);
    assert_eq!(said(&two.read(&chat, &ana).await).len(), 2);
}
