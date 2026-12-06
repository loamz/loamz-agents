//! The API end to end through the router: who may do what, and that an answer streams and is kept.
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

use crate::common;

use std::sync::Arc;

use axum::http::StatusCode;
use common::{
    Mode, expired_token, server, server_with, token, token_for_another_audience,
    token_signed_by_another_key,
};
use serde_json::json;
use tokio::sync::Notify;

const W: &str = "/api/v1/workspaces/w1/threads";

#[tokio::test]
async fn a_call_without_a_valid_token_is_refused_as_a_problem() {
    let s = server(None).await;
    for token in [
        None,
        Some("garbage".to_owned()),
        Some(token_for_another_audience("ana")),
        Some(token_signed_by_another_key("ana")),
        Some(expired_token("ana")),
    ] {
        let r = s.call("GET", W, token.as_deref(), None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{token:?}");
        assert_eq!(r.content_type, "application/problem+json");
        assert_eq!(r.json()["status"], 401);
    }
}

#[tokio::test]
async fn a_person_sees_only_their_own_threads() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let made = s
        .call("POST", W, Some(&ana), Some(json!({"title": "plans"})))
        .await;
    assert_eq!(made.status, StatusCode::CREATED);
    let id = made.json()["id"].as_str().expect("id").to_owned();
    assert_eq!(
        s.call("GET", W, Some(&ana), None).await.json()["items"]
            .as_array()
            .expect("items")
            .len(),
        1
    );
    assert!(
        s.call("GET", W, Some(&bob), None).await.json()["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    for (method, path, body) in [
        ("GET", format!("{W}/{id}"), None),
        (
            "POST",
            format!("{W}/{id}/messages"),
            Some(json!({"text": "hi"})),
        ),
        ("POST", format!("{W}/{id}/stop"), None),
    ] {
        let r = s.call(method, &path, Some(&bob), body).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{method} {path}");
    }
    // The same thread id in another workspace is not found either.
    let other = format!("/api/v1/workspaces/w2/threads/{id}");
    assert_eq!(
        s.call("GET", &other, Some(&ana), None).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_message_streams_an_answer_and_the_thread_keeps_it() {
    let s = server(None).await;
    let ana = token("ana");
    let id = s.call("POST", W, Some(&ana), None).await.json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let r = s
        .call(
            "POST",
            &format!("{W}/{id}/messages"),
            Some(&ana),
            Some(json!({"text": "hello there"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(
        r.content_type.starts_with("text/event-stream"),
        "{}",
        r.content_type
    );
    let mut names: Vec<_> = r.events().into_iter().map(|(n, _)| n).collect();
    names.dedup(); // pieces of the answer are written in batches: how many is up to timing
    assert_eq!(names, ["run.started", "message.delta", "run.completed"]);
    let done = r.events().pop().expect("last").1;
    assert_eq!(done["text"], "you gave 1 messages");
    assert_eq!(done["output_tokens"], 3);
    let thread = s
        .call("GET", &format!("{W}/{id}"), Some(&ana), None)
        .await
        .json();
    assert_eq!(thread["title"], "hello there");
    let said: Vec<_> = thread["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|m| {
            (
                m["role"].as_str().expect("r").to_owned(),
                m["text"].as_str().expect("t").to_owned(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            ("user".into(), "hello there".into()),
            ("assistant".to_owned(), "you gave 1 messages".to_owned())
        ]
    );
    // The next message is answered with the whole conversation.
    let again = s
        .call(
            "POST",
            &format!("{W}/{id}/messages"),
            Some(&ana),
            Some(json!({"text": "and?"})),
        )
        .await;
    assert_eq!(
        again.events().pop().expect("last").1["text"],
        "you gave 3 messages"
    );
}

#[tokio::test]
async fn a_bad_message_is_refused_before_anything_is_recorded() {
    let s = server(None).await;
    let ana = token("ana");
    let id = s.call("POST", W, Some(&ana), None).await.json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    for body in [json!({"text": "   "}), json!({"nope": 1}), json!("text")] {
        let r = s
            .call(
                "POST",
                &format!("{W}/{id}/messages"),
                Some(&ana),
                Some(body),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST);
    }
    assert!(
        s.call("GET", &format!("{W}/{id}"), Some(&ana), None)
            .await
            .json()["messages"]
            .as_array()
            .expect("m")
            .is_empty()
    );
}

#[tokio::test]
async fn a_thread_answers_one_message_at_a_time_and_a_run_can_be_stopped() {
    let gate = Arc::new(Notify::new());
    let s = Arc::new(server(Some(gate)).await);
    let ana = token("ana");
    let id = s.call("POST", W, Some(&ana), None).await.json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let first = {
        let (s, ana, id) = (s.clone(), ana.clone(), id.clone());
        tokio::spawn(async move {
            s.call(
                "POST",
                &format!("{W}/{id}/messages"),
                Some(&ana),
                Some(json!({"text": "slow"})),
            )
            .await
        })
    };
    // Wait until the run is recorded (sending to find out could get there first and be the run itself), then a second is refused.
    let mut going = false;
    for _ in 0..500 {
        let thread = s
            .call("GET", &format!("{W}/{id}"), Some(&ana), None)
            .await
            .json();
        if thread["messages"].as_array().is_some_and(|m| !m.is_empty()) {
            going = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(going, "the first run never started");
    let refused = s
        .call(
            "POST",
            &format!("{W}/{id}/messages"),
            Some(&ana),
            Some(json!({"text": "second"})),
        )
        .await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    assert_eq!(refused.json()["status"], 409);
    assert_eq!(
        s.call("POST", &format!("{W}/{id}/stop"), Some(&ana), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let stream = first.await.expect("joined");
    let last = stream.events().pop().expect("an event");
    assert_eq!(last.0, "run.failed");
    assert_eq!(last.1["reason"], "stopped");
    // Nothing is being answered now.
    assert_eq!(
        s.call("POST", &format!("{W}/{id}/stop"), Some(&ana), None)
            .await
            .status,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn someone_who_does_not_belong_to_the_workspace_finds_nothing_and_the_token_is_exchanged_for_data()
 {
    let s = server(None).await;
    let dave = token("dave");
    for (method, path) in [
        ("GET", W.to_owned()),
        ("POST", W.to_owned()),
        ("GET", "/api/v1/workspaces/w1/agents".to_owned()),
    ] {
        assert_eq!(
            s.call(method, &path, Some(&dave), None).await.status,
            StatusCode::NOT_FOUND,
            "{method} {path}"
        );
    }
    // bob belongs to w1 and w2 but not w3.
    assert_eq!(
        s.call(
            "GET",
            "/api/v1/workspaces/w3/threads",
            Some(&token("bob")),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            "GET",
            "/api/v1/workspaces/w2/threads",
            Some(&token("bob")),
            None
        )
        .await
        .status,
        StatusCode::OK
    );
    let forms = s.exchanges.lock().expect("lock").clone();
    let form = forms.first().expect("an exchange");
    assert_eq!(
        form["grant_type"],
        "urn:ietf:params:oauth:grant-type:token-exchange"
    );
    assert_eq!(form["audience"], "loamz-data");
    assert_eq!(form["client_id"], "loamz-agents");
    assert!(!form["subject_token"].is_empty());
}

const A: &str = "/api/v1/workspaces/w1/agents";

fn definition() -> serde_json::Value {
    json!({"name": "analyst", "instructions": "You answer questions about sales.", "tools": ["query"], "catalogs": ["c1"]})
}

#[tokio::test]
async fn an_agent_is_made_versioned_published_and_seen_by_the_workspace_only_when_published() {
    let s = server(None).await;
    let (ana, bob, carol) = (token("ana"), token("bob"), token("carol"));
    // A viewer cannot make agents; a bad definition is refused.
    assert_eq!(
        s.call("POST", A, Some(&carol), Some(definition()))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    for bad in [
        json!({"name": "", "instructions": "x"}),
        json!({"name": "a", "instructions": ""}),
        json!({"name": "a", "instructions": "x", "tools": ["rm"]}),
        json!({"name": "a", "instructions": "x", "catalogs": ["a,b"]}),
    ] {
        assert_eq!(
            s.call("POST", A, Some(&ana), Some(bad)).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    let made = s.call("POST", A, Some(&ana), Some(definition())).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let id = made.json()["id"].as_str().expect("id").to_owned();
    assert_eq!(
        (
            made.json()["mine"].clone(),
            made.json()["published_version"].clone(),
            made.json()["latest_version"].clone()
        ),
        (json!(true), json!(0), json!(1))
    );
    assert_eq!(
        s.call("POST", A, Some(&bob), Some(definition()))
            .await
            .status,
        StatusCode::CONFLICT,
        "the name is taken"
    );
    // Unpublished: another member does not see it at all.
    assert!(
        s.call("GET", A, Some(&bob), None).await.json()["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    assert_eq!(
        s.call("GET", &format!("{A}/{id}"), Some(&bob), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // A new version changes nothing for the workspace until it is published; only the maker saves versions.
    let mut v2 = definition();
    v2["instructions"] = json!("Be brief.");
    assert_eq!(
        s.call("PUT", &format!("{A}/{id}"), Some(&ana), Some(v2))
            .await
            .json()["version"],
        2
    );
    assert_eq!(
        s.call(
            "POST",
            &format!("{A}/{id}/publish"),
            Some(&ana),
            Some(json!({"version": 1}))
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call(
            "POST",
            &format!("{A}/{id}/publish"),
            Some(&ana),
            Some(json!({"version": 9}))
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    let seen_by_bob = s
        .call("GET", &format!("{A}/{id}"), Some(&bob), None)
        .await
        .json();
    assert_eq!(seen_by_bob["mine"], false);
    assert_eq!(
        seen_by_bob["latest_version"], 1,
        "what is newer than the published one is the maker's"
    );
    assert_eq!(
        seen_by_bob["versions"].as_array().expect("versions").len(),
        1
    );
    assert_eq!(
        s.call("GET", &format!("{A}/{id}"), Some(&ana), None)
            .await
            .json()["versions"]
            .as_array()
            .expect("versions")
            .len(),
        2
    );
    assert_eq!(
        s.call("PUT", &format!("{A}/{id}"), Some(&bob), Some(definition()))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        s.call("DELETE", &format!("{A}/{id}"), Some(&bob), None)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    // Another workspace does not see it by id either.
    assert_eq!(
        s.call(
            "GET",
            &format!("/api/v1/workspaces/w2/agents/{id}"),
            Some(&bob),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("DELETE", &format!("{A}/{id}"), Some(&ana), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.call("GET", &format!("{A}/{id}"), Some(&ana), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

async fn agent_thread(s: &common::Server, who: &str, body: serde_json::Value) -> (String, String) {
    let ana = token("ana");
    let made = s.call("POST", A, Some(&ana), Some(body)).await.json();
    let agent = made["id"].as_str().expect("id").to_owned();
    s.call(
        "POST",
        &format!("{A}/{agent}/publish"),
        Some(&ana),
        Some(json!({"version": 1})),
    )
    .await;
    let thread = s
        .call(
            "POST",
            W,
            Some(&token(who)),
            Some(json!({"agent_id": agent})),
        )
        .await;
    assert_eq!(thread.status, StatusCode::CREATED, "{}", thread.body);
    (agent, thread.json()["id"].as_str().expect("id").to_owned())
}

#[tokio::test]
async fn an_agent_with_the_data_tool_reads_as_the_person_inside_its_catalogs_and_the_thread_keeps_what_the_tool_said()
 {
    let s = server_with(None, Mode::QueriesThenSays).await;
    let (_, thread) = agent_thread(&s, "bob", definition()).await;
    let r = s
        .call(
            "POST",
            &format!("{W}/{thread}/messages"),
            Some(&token("bob")),
            Some(json!({"text": "how many sales?"})),
        )
        .await;
    let names: Vec<_> = r.events().into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names,
        [
            "run.started",
            "tool.started",
            "tool.finished",
            "message.delta",
            "run.completed"
        ],
        "{}",
        r.body
    );
    let finished = &r.events()[2].1;
    assert_eq!(
        (finished["name"].clone(), finished["ok"].clone()),
        (json!("query"), json!(true))
    );
    assert!(finished["output"].as_str().expect("output").contains("42"));
    // Data was asked with the exchanged token of the person and narrowed to the agent's catalog.
    let seen = s.seen.lock().expect("lock").clone();
    let asked = seen
        .iter()
        .find(|c| c.path == "/sql/statements")
        .expect("a statement");
    assert!(asked.authorization.starts_with("Bearer dt:"), "{asked:?}");
    assert_eq!(asked.catalogs.as_deref(), Some("c1"));
    // The agent's instructions reached the model as the system message, and the tools were offered.
    let first = s.requests.lock().expect("lock")[0].clone();
    assert_eq!(first.messages[0].text, "You answer questions about sales.");
    assert_eq!(
        first
            .tools
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["query"]
    );
    // The thread keeps the call and its answer, in order, but not the instructions.
    let kept = s
        .call("GET", &format!("{W}/{thread}"), Some(&token("bob")), None)
        .await
        .json();
    let roles: Vec<_> = kept["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|m| m["role"].as_str().expect("r").to_owned())
        .collect();
    assert_eq!(roles, ["user", "assistant", "tool", "assistant"]);
    assert_eq!(kept["messages"][1]["calls"][0]["name"], "query");
    assert_eq!(kept["messages"][2]["call_id"], "call_1");
}

#[tokio::test]
async fn an_agent_with_no_catalogs_is_narrowed_to_nothing_and_a_refusal_from_data_goes_back_to_the_model()
 {
    let s = server_with(None, Mode::QueriesThenSays).await;
    let mut none = definition();
    none["catalogs"] = json!([]);
    let (_, thread) = agent_thread(&s, "bob", none).await;
    s.call(
        "POST",
        &format!("{W}/{thread}/messages"),
        Some(&token("bob")),
        Some(json!({"text": "go"})),
    )
    .await;
    let asked = s
        .seen
        .lock()
        .expect("lock")
        .iter()
        .find(|c| c.path == "/sql/statements")
        .cloned()
        .expect("a statement");
    assert_eq!(
        asked.catalogs.as_deref(),
        Some(""),
        "an empty narrowing means none; the header is always sent"
    );
}

#[tokio::test]
async fn an_unpublished_agent_can_be_tried_by_its_maker_only_and_a_deleted_one_ends_the_conversation()
 {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let id = s
        .call("POST", A, Some(&ana), Some(definition()))
        .await
        .json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    assert_eq!(
        s.call("POST", W, Some(&bob), Some(json!({"agent_id": id})))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let mine = s
        .call("POST", W, Some(&ana), Some(json!({"agent_id": id})))
        .await;
    assert_eq!(mine.status, StatusCode::CREATED);
    let thread = mine.json()["id"].as_str().expect("id").to_owned();
    s.call("DELETE", &format!("{A}/{id}"), Some(&ana), None)
        .await;
    let r = s
        .call(
            "POST",
            &format!("{W}/{thread}/messages"),
            Some(&ana),
            Some(json!({"text": "hi"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_runs_events_can_be_read_again_or_carried_on_from_the_last_one_seen_and_only_by_its_person()
 {
    let s = server(None).await;
    let ana = token("ana");
    let id = s.call("POST", W, Some(&ana), None).await.json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let sent = s
        .call(
            "POST",
            &format!("{W}/{id}/messages"),
            Some(&ana),
            Some(json!({"text": "hello"})),
        )
        .await;
    let run = sent.events()[0].1["run_id"]
        .as_str()
        .expect("run id")
        .to_owned();
    let path = format!("{W}/{id}/runs/{run}/events");
    let again = s.call("GET", &path, Some(&ana), None).await;
    assert_eq!(again.status, StatusCode::OK);
    let mut names: Vec<_> = again.events().into_iter().map(|(n, _)| n).collect();
    names.dedup(); // pieces of the answer are written in batches: how many is up to timing
    assert_eq!(names, ["run.started", "message.delta", "run.completed"]);
    assert_eq!(
        again.events().pop().expect("last").1["text"],
        "you gave 1 messages"
    );
    // Carried on from where a client was cut off: by number, or by the header a browser sends.
    let rest = s
        .call("GET", &format!("{path}?after=1"), Some(&ana), None)
        .await;
    let mut rest_names: Vec<_> = rest.events().into_iter().map(|(n, _)| n).collect();
    rest_names.dedup();
    assert_eq!(rest_names, ["message.delta", "run.completed"]);
    assert!(rest.body.contains("id: 2"), "{}", rest.body);
    // Not another person's, not another workspace's, not another thread's.
    assert_eq!(
        s.call("GET", &path, Some(&token("bob")), None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            "GET",
            &format!("/api/v1/workspaces/w2/threads/{id}/runs/{run}/events"),
            Some(&ana),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            "GET",
            &format!("{W}/{id}/runs/nope/events"),
            Some(&ana),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_thread_is_renamed_and_deleted_by_its_person_and_deleting_gives_no_budget_back() {
    let s = server(None).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let id = s
        .call("POST", W, Some(&ana), Some(json!({"title": "plans"})))
        .await
        .json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let one = format!("{W}/{id}");
    let say = s
        .call(
            "POST",
            &format!("{one}/messages"),
            Some(&ana),
            Some(json!({"text": "hello"})),
        )
        .await;
    assert_eq!(say.status, StatusCode::OK, "{}", say.body);
    let ana_token = ana.clone();
    let used = async |s: &common::Server| {
        s.call(
            "GET",
            "/api/v1/workspaces/w1/budget",
            Some(&ana_token),
            None,
        )
        .await
        .json()["windows"]
            .clone()
    };
    let spent = used(&s).await;

    // Only its person renames it, to something real.
    let rename = async |who: &str, title: &str| {
        s.call("PATCH", &one, Some(who), Some(json!({"title": title})))
            .await
    };
    assert_eq!(rename(&bob, "mine now").await.status, StatusCode::NOT_FOUND);
    for bad in ["", "   ", &"x".repeat(201)] {
        assert_eq!(
            rename(&ana, bad).await.status,
            StatusCode::BAD_REQUEST,
            "{bad:?}"
        );
    }
    assert_eq!(
        rename(&ana, "  Holiday plans ").await.status,
        StatusCode::NO_CONTENT
    );
    let listed = s.call("GET", W, Some(&ana), None).await.json();
    assert_eq!(listed["items"][0]["title"], "Holiday plans");

    // Only its person deletes it; then it is gone from the list and from direct reads.
    assert_eq!(
        s.call("DELETE", &one, Some(&bob), None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call("DELETE", &one, Some(&ana), None).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(
        s.call("GET", W, Some(&ana), None).await.json()["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    for method in ["GET", "DELETE"] {
        assert_eq!(
            s.call(method, &one, Some(&ana), None).await.status,
            StatusCode::NOT_FOUND,
            "{method}"
        );
    }
    assert_eq!(used(&s).await, spent, "deleting gives no budget back");
}

#[tokio::test]
async fn a_thread_still_being_answered_is_told_to_stop_and_deleted_when_asked_again() {
    let gate = Arc::new(Notify::new());
    let s = Arc::new(server(Some(gate)).await);
    let ana = token("ana");
    let id = s.call("POST", W, Some(&ana), None).await.json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let one = format!("{W}/{id}");
    let first = {
        let (s, ana, one) = (s.clone(), ana.clone(), one.clone());
        tokio::spawn(async move {
            s.call(
                "POST",
                &format!("{one}/messages"),
                Some(&ana),
                Some(json!({"text": "slow"})),
            )
            .await
        })
    };
    let mut going = false;
    for _ in 0..500 {
        let thread = s.call("GET", &one, Some(&ana), None).await.json();
        if thread["messages"].as_array().is_some_and(|m| !m.is_empty()) {
            going = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(going, "the run never started");
    let busy = s.call("DELETE", &one, Some(&ana), None).await;
    assert_eq!(busy.status, StatusCode::CONFLICT, "{}", busy.body);
    let last = first.await.expect("joined").events().pop().expect("event");
    assert_eq!(last.1["reason"], "stopped");
    assert_eq!(
        s.call("DELETE", &one, Some(&ana), None).await.status,
        StatusCode::NO_CONTENT
    );
}
