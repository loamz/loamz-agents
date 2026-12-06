//! The code interpreter as the server uses it: a conversation has one interpreter and one folder, the folder is its owner's alone, and
//! erasing the person takes both. The sandbox itself is tried against real gVisor in `loamz-sandbox`.
#![allow(clippy::expect_used, clippy::too_many_lines)]

use crate::common;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::http::StatusCode;
use common::{standalone_with_code, token};
use loamz_sandbox::{CodeRunner, Error, ExecRequest, ExecResult, FileChange, OpenSession, Session};
use serde_json::json;

#[derive(Default)]
struct Recorder {
    opened: Mutex<Vec<OpenSession>>,
    ran: Mutex<Vec<(String, String)>>,
    closed: Mutex<Vec<String>>,
    /// Answer the first `open` as for an interpreter that had stopped.
    stopped: Mutex<bool>,
}

#[async_trait]
impl CodeRunner for Recorder {
    async fn open(&self, request: OpenSession) -> Result<Session, Error> {
        if std::mem::take(&mut *self.stopped.lock().expect("lock")) {
            return Err(Error::Gone);
        }
        let id = request.id.clone();
        self.opened.lock().expect("lock").push(request);
        Ok(Session { id })
    }

    async fn exec(&self, id: &str, request: ExecRequest) -> Result<ExecResult, Error> {
        self.ran
            .lock()
            .expect("lock")
            .push((id.to_owned(), request.code));
        Ok(ExecResult {
            ok: true,
            stdout: "42\n".into(),
            stderr: String::new(),
            truncated: false,
            files: vec![FileChange {
                path: "answer.csv".into(),
                size: 3,
            }],
        })
    }

    async fn close(&self, id: &str) -> Result<(), Error> {
        self.closed.lock().expect("lock").push(id.to_owned());
        Ok(())
    }
}

#[tokio::test]
async fn a_conversation_has_its_own_interpreter_and_a_folder_that_is_its_owners_alone() {
    let runner = Arc::new(Recorder::default());
    *runner.stopped.lock().expect("lock") = true;
    let s = standalone_with_code(runner.clone()).await;
    let (ana, bob) = (token("ana"), token("bob"));
    let ws = s
        .call(
            "POST",
            "/api/v1/workspaces",
            Some(&ana),
            Some(json!({"name": "Lab"})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("workspace")
        .to_owned();
    let base = format!("/api/v1/workspaces/{ws}");
    s.call(
        "PUT",
        &format!("{base}/members/bob"),
        Some(&ana),
        Some(json!({"role": "admin"})),
    )
    .await;

    let tools = s
        .call("GET", &format!("{base}/tools"), Some(&ana), None)
        .await;
    assert!(tools.body.contains("run_python"), "{}", tools.body);
    let agent = s
        .call(
            "POST",
            &format!("{base}/agents"),
            Some(&ana),
            Some(json!({"name": "Analyst", "instructions": "Compute.", "tools": ["run_python"]})),
        )
        .await;
    assert_eq!(agent.status, StatusCode::CREATED, "{}", agent.body);
    let thread = s
        .call(
            "POST",
            &format!("{base}/threads"),
            Some(&ana),
            Some(json!({"title": "Sums", "agent_id": agent.json()["id"]})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("thread")
        .to_owned();
    // Before anything is in it, the folder lists as empty; someone else's conversation does not exist.
    let empty = format!("{base}/files/chat-{thread}");
    let mine = s.call("GET", &empty, Some(&ana), None).await;
    assert_eq!(mine.json()["items"], json!([]), "{}", mine.body);
    assert_eq!(
        s.call("GET", &empty, Some(&bob), None).await.status,
        StatusCode::NOT_FOUND
    );
    let run = s
        .call(
            "POST",
            &format!("{base}/threads/{thread}/messages"),
            Some(&ana),
            Some(json!({"text": "Six sevens?"})),
        )
        .await;
    assert!(run.body.contains("run.completed"), "{}", run.body);
    assert!(run.body.contains("answer.csv"), "{}", run.body);

    // The stopped interpreter was closed and a new one opened, on the conversation's folder.
    assert_eq!(*runner.closed.lock().expect("lock"), vec![thread.clone()]);
    let opened = runner.opened.lock().expect("lock")[0].clone();
    assert_eq!(opened.id, thread);
    assert_eq!(opened.mounts.len(), 1);
    assert_eq!(opened.mounts[0].target, "/workspace");
    assert_eq!(opened.mounts[0].source, format!("{ws}/chat-{thread}"));
    assert!(!opened.mounts[0].read_only);
    assert_eq!(
        runner.ran.lock().expect("lock")[0],
        (thread.clone(), "print(6 * 7)".into())
    );
    let folder = s.folders.join(&ws).join(format!("chat-{thread}"));
    assert!(folder.is_dir(), "the folder both sides see");

    // Another member, even an admin, does not find the folder, and nobody imports it into shared knowledge.
    std::fs::write(folder.join("answer.csv"), "42\n").expect("write");
    let file = format!("{base}/files/chat-{thread}/answer.csv");
    assert_eq!(
        s.call("GET", &file, Some(&ana), None).await.status,
        StatusCode::OK
    );
    for (method, path) in [
        ("GET", file.clone()),
        ("GET", format!("{base}/files/chat-{thread}")),
        ("DELETE", file.clone()),
        ("PUT", file.clone()),
    ] {
        let reply = s.call(method, &path, Some(&bob), None).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{method} {path}");
    }
    let collection = s
        .call(
            "POST",
            &format!("{base}/collections"),
            Some(&bob),
            Some(json!({"name": "Shared"})),
        )
        .await;
    let import = s
        .call(
            "POST",
            &format!(
                "{base}/collections/{}/import",
                collection.json()["id"].as_str().expect("id")
            ),
            Some(&bob),
            Some(json!({"volume": format!("chat-{thread}"), "path": ""})),
        )
        .await;
    assert_eq!(import.status, StatusCode::BAD_REQUEST, "{}", import.body);

    // Erasing the person takes the folder and the interpreter.
    let erased = s
        .call(
            "POST",
            &format!("{base}/erasures"),
            Some(&bob),
            Some(json!({"subject": "ana"})),
        )
        .await;
    assert_eq!(erased.status, StatusCode::OK, "{}", erased.body);
    assert!(!folder.exists());
    assert_eq!(runner.closed.lock().expect("lock").len(), 2);
}
