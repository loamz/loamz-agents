//! Talking in a conversation as a client does: open its stream, say something, and read to the end of the answer.
#![allow(clippy::expect_used)]

use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};

use crate::common::{Reply, Server};

/// What an answer ends with.
const ENDS: [&str; 3] = ["run.completed", "run.waiting", "run.failed"];

/// The open stream of a conversation.
pub struct Live {
    body: Body,
    /// What has come and was not given out yet.
    text: String,
}

impl Live {
    /// Everything up to the first event with one of these names.
    pub async fn until(&mut self, names: &[&str]) -> Reply {
        let mut read = 0;
        let end = loop {
            if let Some(end) = self.text[read..].find("\n\n") {
                let block = &self.text[read..read + end];
                read += end + 2;
                let name = block.lines().find_map(|l| l.strip_prefix("event:"));
                if name.is_some_and(|name| names.contains(&name.trim())) {
                    break read;
                }
                continue;
            }
            let frame = tokio::time::timeout(Duration::from_secs(10), self.body.frame()).await;
            let frame = frame.unwrap_or_else(|_| panic!("{names:?} did not come: {}", self.text));
            let frame = frame.expect("the stream ended").expect("a frame");
            let data = frame.into_data().expect("data");
            self.text
                .push_str(std::str::from_utf8(&data).expect("text"));
        };
        let rest = self.text.split_off(end);
        Reply {
            status: StatusCode::OK,
            content_type: "text/event-stream".into(),
            body: std::mem::replace(&mut self.text, rest),
        }
    }

    /// Everything up to the end of the next answer.
    pub async fn answer(&mut self) -> Reply {
        self.until(&ENDS).await
    }

    /// Whether the server has ended the stream.
    pub async fn ended(&mut self) -> bool {
        let next = tokio::time::timeout(Duration::from_secs(10), self.body.frame()).await;
        next.expect("it goes on").is_none()
    }
}

impl Server {
    /// Starts a conversation in a workspace and gives its path.
    pub async fn chat(&self, workspace: &str, token: &str, body: Value) -> String {
        let sessions = format!("{workspace}/sessions");
        let made = self.call("POST", &sessions, Some(token), Some(body)).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        format!("{sessions}/{}", made.json()["id"].as_str().expect("id"))
    }

    /// Opens the stream of a conversation, behind what `after` names.
    pub async fn live(&self, chat: &str, token: &str, after: i64) -> Live {
        let request = Request::get(format!("{chat}/live?after={after}"))
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty());
        let response = self.open(request.expect("request")).await;
        assert_eq!(response.status(), StatusCode::OK);
        Live {
            body: response.into_body(),
            text: String::new(),
        }
    }

    /// The conversation as it stands.
    pub async fn read(&self, chat: &str, token: &str) -> Value {
        let read = self.call("GET", chat, Some(token), None).await;
        assert_eq!(read.status, StatusCode::OK, "{}", read.body);
        read.json()
    }

    /// Says something and reads the answer to its end. A refusal is given as it is.
    pub async fn say(&self, chat: &str, token: &str, body: Value) -> Reply {
        let after = self.read(chat, token).await["live"].as_i64();
        let mut live = self.live(chat, token, after.expect("live")).await;
        let messages = format!("{chat}/messages");
        let sent = self.call("POST", &messages, Some(token), Some(body)).await;
        if sent.status != StatusCode::ACCEPTED {
            return sent;
        }
        live.answer().await
    }

    /// Says a text in a new conversation and reads the answer to its end.
    pub async fn ask(&self, workspace: &str, token: &str, agent: &Value, text: &str) -> Reply {
        let chat = self
            .chat(workspace, token, json!({ "agent_id": agent }))
            .await;
        self.say(&chat, token, json!({ "text": text })).await
    }
}
