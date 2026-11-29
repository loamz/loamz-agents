//! `OpenAI`'s chat completions, streamed. A thin typed client: the whole job is one request and a server-sent event stream.

use async_stream::try_stream;
use futures_util::StreamExt;
use loamz_agents_kernel::{Model, ModelError, ModelEvent, ModelRequest, Usage, model::ModelStream};
use serde::Deserialize;
use serde_json::json;

/// The key is never printed: this type has no `Debug`.
pub struct OpenAi {
    http: reqwest::Client,
    base: String,
    key: String,
    model: String,
}

impl OpenAi {
    /// `base` is the API root without a path (`https://api.openai.com`); `model` the vendor's name for it.
    #[must_use]
    pub fn new(base: &str, key: String, model: &str) -> Self {
        Self {
            http: reqwest::Client::new(),
            base: base.trim_end_matches('/').to_owned(),
            key,
            model: model.to_owned(),
        }
    }
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<WireUsage>,
}

#[derive(Deserialize)]
struct Choice {
    delta: Delta,
}

#[derive(Deserialize)]
struct Delta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct WireUsage {
    prompt_tokens: u64,
    completion_tokens: u64,
}

#[derive(Deserialize)]
struct Failure {
    error: FailureBody,
}

#[derive(Deserialize)]
struct FailureBody {
    message: String,
}

/// What a person may be told of a refusal: the vendor's words, except for a refused key (its message quotes part of the key).
fn refusal(status: u16, body: &str) -> String {
    if status == 401 || status == 403 {
        return "the model provider refused the key".into();
    }
    serde_json::from_str::<Failure>(body).map_or_else(
        |_| format!("the model provider answered {status}"),
        |f| f.error.message,
    )
}

impl Model for OpenAi {
    fn name(&self) -> &str {
        &self.model
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let http = self.http.clone();
        let url = format!("{}/v1/chat/completions", self.base);
        let key = self.key.clone();
        let body = json!({
            "model": self.model,
            "stream": true,
            "stream_options": {"include_usage": true},
            "max_completion_tokens": request.max_output_tokens,
            "messages": request.messages.iter().map(|m| json!({"role": m.role.as_str(), "content": m.text})).collect::<Vec<_>>(),
        });
        Box::pin(try_stream! {
            let response = http
                .post(&url)
                .bearer_auth(&key)
                .json(&body)
                .send()
                .await
                .map_err(|_| ModelError::Transport("the model provider could not be reached".into()))?;
            let status = response.status().as_u16();
            if status != 200 {
                let text = response.text().await.unwrap_or_default();
                Err(ModelError::Provider(refusal(status, &text)))?;
                return;
            }
            let mut bytes = response.bytes_stream();
            let mut pending = String::new();
            let mut usage = Usage::default();
            while let Some(piece) = bytes.next().await {
                let piece = piece.map_err(|_| ModelError::Transport("the model provider's answer broke off".into()))?;
                pending.push_str(&String::from_utf8_lossy(&piece));
                while let Some(end) = pending.find('\n') {
                    let line: String = pending.drain(..=end).collect();
                    let Some(data) = line.trim().strip_prefix("data:") else { continue };
                    let data = data.trim();
                    if data == "[DONE]" {
                        yield ModelEvent::Done(usage);
                        return;
                    }
                    let chunk: Chunk = serde_json::from_str(data)
                        .map_err(|_| ModelError::Transport("the model provider sent something unreadable".into()))?;
                    if let Some(u) = chunk.usage {
                        usage = Usage { input_tokens: u.prompt_tokens, output_tokens: u.completion_tokens };
                    }
                    for choice in chunk.choices {
                        if let Some(text) = choice.delta.content.filter(|t| !t.is_empty()) {
                            yield ModelEvent::Delta(text);
                        }
                    }
                }
            }
        })
    }
}
