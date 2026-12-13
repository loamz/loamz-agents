//! `OpenAI`'s Responses API, streamed. It is the one that lets a tool's answer carry pictures and files. A thin typed client: the whole
//! job is one request and a server-sent event stream.

mod embed;
mod send;
mod wire;

use std::time::Duration;

use async_stream::try_stream;
use loamz_agents_kernel::{
    Model, ModelError, ModelEvent, ModelRequest, ToolCall, Usage, model::ModelStream,
};
use serde::Deserialize;
use serde_json::Value;

pub use embed::OpenAiEmbedder;
use send::{FailureBody, Gate};

/// The most that is read without the end of a line: a whole answer is repeated in the last one.
const MAX_LINE: usize = 16 * 1024 * 1024;
/// The most tool calls taken from one answer.
const MAX_CALLS: usize = 32;

/// The key is never printed: this type has no `Debug`.
pub struct OpenAi {
    http: reqwest::Client,
    base: String,
    key: String,
    model: String,
    gate: Gate,
}

impl OpenAi {
    /// `base` is the API root without a path (`https://api.openai.com`); `model` the vendor's name for it.
    #[must_use]
    pub fn new(base: &str, key: String, model: &str) -> Self {
        Self {
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
            base: base.trim_end_matches('/').to_owned(),
            key,
            model: model.to_owned(),
            gate: Gate::default(),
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
    Item { item: Value },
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

#[derive(Clone, Copy, Deserialize)]
struct WireUsage {
    input_tokens: u64,
    output_tokens: u64,
    input_tokens_details: Option<InputDetails>,
}

#[derive(Clone, Copy, Deserialize)]
struct InputDetails {
    #[serde(default)]
    cached_tokens: u64,
}

impl From<WireUsage> for Usage {
    fn from(u: WireUsage) -> Self {
        Self {
            input_tokens: u.input_tokens,
            output_tokens: u.output_tokens,
            cached_tokens: u.input_tokens_details.map_or(0, |d| d.cached_tokens),
        }
    }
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

async fn send_request(
    gate: &Gate,
    post: reqwest::RequestBuilder,
    body: Result<Vec<u8>, serde_json::Error>,
    fallback_request: Option<ModelRequest>,
    model: &str,
) -> Result<send::Begun, ModelError> {
    let unwritable = |_| ModelError::Transport("the request could not be written".into());
    let retry = post.try_clone();
    match (
        gate.send(post.body(body.map_err(unwritable)?)).await,
        fallback_request,
        retry,
    ) {
        (Ok(stream), ..) => Ok(stream),
        // A vendor does not take back what it sealed for another key. Then the model is told what it said, without its thoughts.
        (Err(refused), Some(request), Some(retry)) if refused.invalid => {
            let body = wire::body(model, &request, false).map_err(unwritable)?;
            gate.send(retry.body(body)).await.map_err(Into::into)
        }
        (Err(refused), ..) => Err(refused.into()),
    }
}

fn collect_tool_call(item: &Value, calls: &mut Vec<PendingCall>) -> Result<(), ModelError> {
    if let OutputItem::FunctionCall {
        call_id,
        name,
        arguments,
    } = OutputItem::deserialize(item).map_err(|_| unreadable())?
    {
        if calls.len() >= MAX_CALLS {
            return Err(ModelError::Provider(
                "the model asked for too many tools at once".into(),
            ));
        }
        calls.push(PendingCall {
            id: call_id,
            name,
            arguments,
        });
    }
    Ok(())
}

impl PendingCall {
    fn into_call(self, aliases: &std::collections::HashMap<String, String>) -> ToolCall {
        // Arguments that are not JSON go to the tool as nothing; the tool says what it needs and the model tries again.
        let arguments = serde_json::from_str(&self.arguments).unwrap_or(Value::Null);
        let name = aliases.get(&self.name).cloned().unwrap_or(self.name);
        ToolCall {
            id: self.id,
            name,
            arguments,
        }
    }
}

impl Model for OpenAi {
    fn name(&self) -> &str {
        &self.model
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let aliases = wire::aliases(&request.tools);
        let body = wire::body(&self.model, &request, true);
        // Kept only where it may be sent a second time, in plain words.
        let fallback_request = wire::has_originals(&self.model, &request).then_some(request);
        let (gate, model) = (self.gate.clone(), self.model.clone());
        let post = self
            .http
            .post(format!("{}/v1/responses", self.base))
            .bearer_auth(&self.key)
            .header("content-type", "application/json");
        Box::pin(try_stream! {
            let mut stream = send_request(&gate, post, body, fallback_request, &model).await?;
            let mut lines = Lines::default();
            let mut calls: Vec<PendingCall> = Vec::new();
            let mut items: Vec<Value> = Vec::new();
            let mut received_text = false;
            while let Some(piece) = stream.response.chunk().await.map_err(|_| ModelError::Transport("the model provider's answer broke off".into()))? {
                lines.add(&piece)?;
                while let Some(event) = lines.next()? {
                    match event {
                        Event::Text { delta } | Event::Refusal { delta } if !delta.is_empty() => {
                            received_text = true;
                            yield ModelEvent::Delta(delta);
                        }
                        Event::Item { item } => {
                            collect_tool_call(&item, &mut calls)?;
                            items.push(item);
                        }
                        Event::Completed { response } | Event::Incomplete { response } => {
                            let whole = response.incomplete_details.is_none();
                            let reason = response.incomplete_details.map(|d| d.reason);
                            if let Some(why) = unanswered(reason.as_deref(), !received_text || !calls.is_empty()) {
                                Err(ModelError::Provider(why.into()))?;
                            }
                            for call in calls.drain(..) {
                                yield ModelEvent::Call(call.into_call(&aliases));
                            }
                            if whole && let Some(original) = wire::keep(&model, std::mem::take(&mut items)) {
                                yield ModelEvent::Original(original);
                            }
                            yield ModelEvent::Done(response.usage.map(Usage::from).unwrap_or_default());
                            return;
                        }
                        Event::Failed { response } => {
                            let why = response.error.map_or_else(|| "the model provider could not answer".into(), |e| e.message);
                            Err(ModelError::Provider(why))?;
                        }
                        Event::Error { message } => Err(ModelError::Provider(message))?,
                        Event::Text { .. } | Event::Refusal { .. } | Event::Other => {}
                    }
                }
            }
        })
    }
}

/// Puts the pieces of a stream together again. A piece can end anywhere, also in the middle of a letter, so only whole lines are read
/// as text.
#[derive(Default)]
struct Lines {
    bytes: Vec<u8>,
    /// Where the next line begins.
    line_start: usize,
    /// How far was looked for its end.
    search_from: usize,
}

impl Lines {
    fn add(&mut self, piece: &[u8]) -> Result<(), ModelError> {
        self.bytes.drain(..self.line_start);
        self.search_from -= self.line_start;
        self.line_start = 0;
        if self.bytes.len() + piece.len() > MAX_LINE {
            return Err(unreadable());
        }
        self.bytes.extend_from_slice(piece);
        Ok(())
    }

    /// The next whole event, if there is one.
    fn next(&mut self) -> Result<Option<Event>, ModelError> {
        while let Some(end) = self.bytes[self.search_from..]
            .iter()
            .position(|b| *b == b'\n')
        {
            let line = &self.bytes[self.line_start..self.search_from + end];
            let event = line
                .trim_ascii()
                .strip_prefix(b"data:")
                .map(|data| serde_json::from_slice(data).map_err(|_| unreadable()));
            self.search_from += end + 1;
            self.line_start = self.search_from;
            if let Some(event) = event {
                return event.map(Some);
            }
        }
        self.search_from = self.bytes.len();
        Ok(None)
    }
}

fn unreadable() -> ModelError {
    ModelError::Transport("the model provider sent something unreadable".into())
}
