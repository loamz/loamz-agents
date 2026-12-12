//! `OpenAI`'s Responses API, streamed. It is the one that lets a tool's answer carry pictures and files. A thin typed client: the whole job is one request and a server-sent event stream.

use std::collections::HashMap;

use async_stream::try_stream;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use loamz_agents_kernel::{
    Attachment, Message, Model, ModelError, ModelEvent, ModelRequest, Role, ToolCall, Usage,
    model::ModelStream,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The most tool calls taken from one answer.
const MAX_CALLS: usize = 32;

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

/// What the stream says, of the parts read here.
#[derive(Deserialize)]
#[serde(tag = "type")]
enum Event {
    #[serde(rename = "response.output_text.delta")]
    Text { delta: String },
    /// What the model says instead when it will not answer.
    #[serde(rename = "response.refusal.delta")]
    Refusal { delta: String },
    #[serde(rename = "response.output_item.done")]
    Item { item: OutputItem },
    #[serde(rename = "response.completed")]
    Completed { response: Final },
    #[serde(rename = "response.incomplete")]
    Incomplete { response: Final },
    #[serde(rename = "response.failed")]
    Failed { response: Final },
    #[serde(rename = "error")]
    Error { message: String },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum OutputItem {
    FunctionCall {
        call_id: String,
        name: String,
        arguments: String,
    },
    #[serde(other)]
    Other,
}

/// The response as it stands when it ends.
#[derive(Deserialize)]
struct Final {
    usage: Option<WireUsage>,
    incomplete_details: Option<Incomplete>,
    error: Option<FailureBody>,
}

#[derive(Deserialize)]
struct Incomplete {
    reason: String,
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

/// A picture or a document as a content part.
fn part(a: &Attachment) -> Value {
    let data = format!("data:{};base64,{}", a.media_type, STANDARD.encode(&a.bytes));
    if a.media_type.starts_with("image/") {
        json!({"type": "input_image", "image_url": data})
    } else {
        json!({"type": "input_file", "filename": a.name, "file_data": data})
    }
}

/// Text alone, or the text followed by what is attached to it.
fn content(m: &Message) -> Value {
    if m.attachments.is_empty() {
        return Value::String(m.text.clone());
    }
    let text = json!({"type": "input_text", "text": m.text});
    std::iter::once(text)
        .filter(|_| !m.text.is_empty())
        .chain(m.attachments.iter().map(part))
        .collect()
}

/// The vendor's input items for one message: a turn that called tools is its words and then one item per call.
fn wire(m: &Message) -> Vec<Value> {
    match m.role {
        Role::Tool => {
            vec![
                json!({"type": "function_call_output", "call_id": m.call_id, "output": content(m)}),
            ]
        }
        Role::Assistant => {
            let said = (!m.text.is_empty() || m.calls.is_empty())
                .then(|| json!({"role": "assistant", "content": m.text}));
            said.into_iter()
                .chain(m.calls.iter().map(|c| {
                    json!({
                        "type": "function_call",
                        "call_id": c.id,
                        "name": wire_name(&c.name),
                        "arguments": c.arguments.to_string(),
                    })
                }))
                .collect()
        }
        role => vec![json!({"role": role.as_str(), "content": content(m)})],
    }
}

#[derive(Clone, Copy, Deserialize)]
struct WireUsage {
    input_tokens: u64,
    output_tokens: u64,
}

impl From<WireUsage> for Usage {
    fn from(u: WireUsage) -> Self {
        Self {
            input_tokens: u.input_tokens,
            output_tokens: u.output_tokens,
        }
    }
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
fn unanswered(reason: Option<&str>, nothing_whole: bool) -> Option<&'static str> {
    match reason {
        Some("max_output_tokens") if nothing_whole => {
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
        let url = format!("{}/v1/responses", self.base);
        let key = self.key.clone();
        // Nothing is kept by the vendor: each request carries the whole conversation.
        let mut body = json!({
            "model": self.model,
            "stream": true,
            "store": false,
            "max_output_tokens": request.max_output_tokens,
            "input": request.messages.iter().flat_map(wire).collect::<Vec<_>>(),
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
                .map(|t| json!({"type": "function", "name": wire_name(&t.name), "description": t.description, "parameters": t.parameters, "strict": false}))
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
            let mut calls: Vec<PendingCall> = Vec::new();
            let mut said = false;
            while let Some(piece) = bytes.next().await {
                let piece = piece.map_err(|_| ModelError::Transport("the model provider's answer broke off".into()))?;
                pending.push_str(&String::from_utf8_lossy(&piece));
                while let Some(end) = pending.find('\n') {
                    let line: String = pending.drain(..=end).collect();
                    let Some(data) = line.trim().strip_prefix("data:") else { continue };
                    let event: Event = serde_json::from_str(data.trim())
                        .map_err(|_| ModelError::Transport("the model provider sent something unreadable".into()))?;
                    match event {
                        Event::Text { delta } | Event::Refusal { delta } if !delta.is_empty() => {
                            said = true;
                            yield ModelEvent::Delta(delta);
                        }
                        Event::Item { item: OutputItem::FunctionCall { call_id, name, arguments } } => {
                            if calls.len() >= MAX_CALLS {
                                Err(ModelError::Provider("the model asked for too many tools at once".into()))?;
                            }
                            calls.push(PendingCall { id: call_id, name, arguments });
                        }
                        Event::Completed { response } | Event::Incomplete { response } => {
                            let reason = response.incomplete_details.map(|d| d.reason);
                            if let Some(why) = unanswered(reason.as_deref(), !said || !calls.is_empty()) {
                                Err(ModelError::Provider(why.into()))?;
                            }
                            for c in calls.drain(..) {
                                // Arguments that are not JSON go to the tool as nothing; the tool says what it needs and the model tries again.
                                let arguments = serde_json::from_str(&c.arguments).unwrap_or(Value::Null);
                                let name = aliases.get(&c.name).cloned().unwrap_or(c.name);
                                yield ModelEvent::Call(ToolCall { id: c.id, name, arguments });
                            }
                            yield ModelEvent::Done(response.usage.map(Usage::from).unwrap_or_default());
                            return;
                        }
                        Event::Failed { response } => {
                            let why = response.error.map_or_else(|| "the model provider could not answer".into(), |e| e.message);
                            Err(ModelError::Provider(why))?;
                        }
                        Event::Error { message } => Err(ModelError::Provider(message))?,
                        Event::Text { .. } | Event::Refusal { .. } | Event::Item { item: OutputItem::Other } | Event::Other => {}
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
