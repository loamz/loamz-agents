//! `OpenAI`'s chat completions, streamed. A thin typed client: the whole job is one request and a server-sent event stream.

use std::collections::HashMap;

use async_stream::try_stream;
use futures_util::StreamExt;
use loamz_agents_kernel::{
    Message, Model, ModelError, ModelEvent, ModelRequest, Role, ToolCall, Usage, model::ModelStream,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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
    /// Why the answer ended, on its last piece.
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Delta {
    content: Option<String>,
    /// What the model says instead when it will not answer.
    refusal: Option<String>,
    #[serde(default)]
    tool_calls: Vec<CallDelta>,
}

/// A piece of a tool call: the first has its id and name, the rest add to its arguments.
#[derive(Deserialize)]
struct CallDelta {
    index: usize,
    id: Option<String>,
    function: Option<FunctionDelta>,
}

#[derive(Deserialize)]
struct FunctionDelta {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Default)]
struct PendingCall {
    id: String,
    name: String,
    arguments: String,
}

/// `OpenAI` function names do not allow the dots in a qualified MCP name.
fn wire_name(name: &str) -> String {
    if name.starts_with("mcp.") {
        let digest = format!("{:x}", Sha256::digest(name.as_bytes()));
        format!("mcp_{}", &digest[..60])
    } else {
        name.into()
    }
}

/// How the vendor wants a message.
fn wire(m: &Message) -> Value {
    match m.role {
        Role::Tool => json!({"role": "tool", "tool_call_id": m.call_id, "content": m.text}),
        Role::Assistant if !m.calls.is_empty() => json!({
            "role": "assistant",
            "content": if m.text.is_empty() { Value::Null } else { Value::String(m.text.clone()) },
            "tool_calls": m.calls.iter().map(|c| json!({
                "id": c.id,
                "type": "function",
                "function": {"name": wire_name(&c.name), "arguments": c.arguments.to_string()},
            })).collect::<Vec<_>>(),
        }),
        role => json!({"role": role.as_str(), "content": m.text}),
    }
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

/// An answer that was cut off or held back is not a success: nothing at all, or half a tool call, is no answer.
fn unanswered(finish_reason: Option<&str>, nothing_whole: bool) -> Option<&'static str> {
    match finish_reason {
        Some("length") if nothing_whole => {
            Some("the model reached its length limit before answering")
        }
        Some("content_filter") => Some("the model provider held the answer back"),
        _ => None,
    }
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
        let mut body = json!({
            "model": self.model,
            "stream": true,
            "stream_options": {"include_usage": true},
            "max_completion_tokens": request.max_output_tokens,
            "messages": request.messages.iter().map(wire).collect::<Vec<_>>(),
        });
        let aliases: HashMap<_, _> = request
            .tools
            .iter()
            .filter(|t| t.name.starts_with("mcp."))
            .map(|t| (wire_name(&t.name), t.name.clone()))
            .collect();
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|t| json!({"type": "function", "function": {"name": wire_name(&t.name), "description": t.description, "parameters": t.parameters}}))
                .collect();
        }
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
            let mut calls: Vec<PendingCall> = Vec::new();
            let mut said = false;
            while let Some(piece) = bytes.next().await {
                let piece = piece.map_err(|_| ModelError::Transport("the model provider's answer broke off".into()))?;
                pending.push_str(&String::from_utf8_lossy(&piece));
                while let Some(end) = pending.find('\n') {
                    let line: String = pending.drain(..=end).collect();
                    let Some(data) = line.trim().strip_prefix("data:") else { continue };
                    let data = data.trim();
                    if data == "[DONE]" {
                        for c in calls.drain(..) {
                            // Arguments that are not JSON go to the tool as nothing; the tool says what it needs and the model tries again.
                            let arguments = serde_json::from_str(&c.arguments).unwrap_or(Value::Null);
                            let name = aliases.get(&c.name).cloned().unwrap_or(c.name);
                            yield ModelEvent::Call(ToolCall { id: c.id, name, arguments });
                        }
                        yield ModelEvent::Done(usage);
                        return;
                    }
                    let chunk: Chunk = serde_json::from_str(data)
                        .map_err(|_| ModelError::Transport("the model provider sent something unreadable".into()))?;
                    if let Some(u) = chunk.usage {
                        usage = Usage { input_tokens: u.prompt_tokens, output_tokens: u.completion_tokens };
                    }
                    for choice in chunk.choices {
                        if let Some(text) = choice.delta.content.or(choice.delta.refusal).filter(|t| !t.is_empty()) {
                            said = true;
                            yield ModelEvent::Delta(text);
                        }
                        for piece in choice.delta.tool_calls {
                            if piece.index > 32 {
                                Err(ModelError::Provider("the model asked for too many tools at once".into()))?;
                            }
                            if calls.len() <= piece.index {
                                calls.resize_with(piece.index + 1, PendingCall::default);
                            }
                            let pending = &mut calls[piece.index];
                            if let Some(id) = piece.id {
                                pending.id = id;
                            }
                            if let Some(f) = piece.function {
                                if let Some(name) = f.name {
                                    pending.name.push_str(&name);
                                }
                                if let Some(a) = f.arguments {
                                    pending.arguments.push_str(&a);
                                }
                            }
                        }
                        if let Some(why) = unanswered(choice.finish_reason.as_deref(), !said || !calls.is_empty()) {
                            Err(ModelError::Provider(why.into()))?;
                        }
                    }
                }
            }
        })
    }
}

/// Text to vectors by `OpenAI`'s embeddings API.
pub struct OpenAiEmbedder {
    http: reqwest::Client,
    base: String,
    key: String,
    model: String,
}

impl OpenAiEmbedder {
    /// `base` is the API root without a path; `model` the vendor's name for it (for example `text-embedding-3-small`).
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
struct Embeddings {
    data: Vec<EmbeddingRow>,
}

#[derive(Deserialize)]
struct EmbeddingRow {
    index: usize,
    embedding: Vec<f32>,
}

#[async_trait::async_trait]
impl loamz_agents_knowledge::Embedder for OpenAiEmbedder {
    fn model(&self) -> &str {
        &self.model
    }

    async fn embed(
        &self,
        texts: &[String],
    ) -> Result<Vec<Vec<f32>>, loamz_agents_knowledge::EmbedError> {
        use loamz_agents_knowledge::EmbedError;
        let response = self
            .http
            .post(format!("{}/v1/embeddings", self.base))
            .bearer_auth(&self.key)
            .json(&json!({"model": self.model, "input": texts}))
            .send()
            .await
            .map_err(|_| EmbedError("the model provider could not be reached".into()))?;
        let status = response.status().as_u16();
        let body = response
            .text()
            .await
            .map_err(|_| EmbedError("the model provider's answer broke off".into()))?;
        if status != 200 {
            return Err(EmbedError(refusal(status, &body)));
        }
        let mut rows = serde_json::from_str::<Embeddings>(&body)
            .map_err(|_| EmbedError("the model provider sent something unreadable".into()))?
            .data;
        if rows.len() != texts.len() {
            return Err(EmbedError(
                "the model provider answered for a different number of texts".into(),
            ));
        }
        rows.sort_by_key(|r| r.index);
        Ok(rows
            .into_iter()
            .map(|r| loamz_agents_knowledge::normalize(r.embedding))
            .collect())
    }
}
