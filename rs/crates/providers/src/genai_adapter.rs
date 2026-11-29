//! The `genai` library as the kernel's `Model` and the knowledge crate's `Embedder`. The library speaks each vendor's protocol, streams, and
//! reads tool calls; this adapter maps our messages to its and its events to ours, and keeps vendor error text (which can quote a key) away
//! from people.

use std::sync::Arc;

use async_stream::try_stream;
use async_trait::async_trait;
use futures_util::StreamExt;
use genai::{
    Client, ModelIden, ServiceTarget,
    adapter::AdapterKind,
    chat::{
        ChatMessage, ChatOptions, ChatRequest, ChatStreamEvent, ContentPart, MessageContent, Tool,
        ToolCall, ToolResponse,
    },
    resolver::{AuthData, AuthResolver, Endpoint, ServiceTargetResolver},
};
use loamz_agents_kernel::{
    Message, Model, ModelError, ModelEvent, ModelRequest, Role, ToolCall as KernelCall, Usage,
    model::ModelStream,
};
use loamz_agents_knowledge::{EmbedError, Embedder};

/// Which vendor a model name belongs to. `genai` decides from the name when this is `None` (and routes some OpenAI models to the
/// newer Responses API); naming the protocol keeps the wire the same everywhere.
#[derive(Clone, Copy, Debug)]
pub enum Vendor {
    /// OpenAI's chat completions, which many other services also speak.
    OpenAiChat,
}

fn client(key: &str, endpoint: Option<&str>, vendor: Option<Vendor>) -> Result<Client, String> {
    let key = key.to_owned();
    let auth = AuthResolver::from_resolver_fn(move |_: ModelIden| {
        Ok(Some(AuthData::from_single(key.clone())))
    });
    let endpoint = endpoint.map(str::to_owned);
    let target = ServiceTargetResolver::from_resolver_fn(move |mut t: ServiceTarget| {
        if let Some(e) = &endpoint {
            t.endpoint = Endpoint::from_owned(e.clone());
        }
        if let Some(Vendor::OpenAiChat) = vendor {
            t.model = ModelIden::new(AdapterKind::OpenAI, t.model.model_name);
        }
        Ok(t)
    });
    Client::builder()
        .with_auth_resolver(auth)
        .with_service_target_resolver(target)
        .build()
        .map_err(|e| e.to_string())
}

/// What a person may be told of a vendor's failure: the vendor's words with anything that looks like a key removed, or a plain
/// sentence for a refused key (its message quotes part of the key).
fn safe(error: &genai::Error) -> String {
    let text = error.to_string();
    let lower = text.to_lowercase();
    if lower.contains("401")
        || lower.contains("403")
        || lower.contains("api key")
        || lower.contains("unauthorized")
        || lower.contains("invalid_api_key")
    {
        return "the model provider refused the key".into();
    }
    // The vendor's own sentence, when its answer carried one.
    if let Some((_, body)) = text.split_once("Body: ")
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(body.trim())
        && let Some(message) = v["error"]["message"].as_str()
    {
        return message.chars().take(300).collect();
    }
    let redacted: Vec<&str> = text
        .split_whitespace()
        .map(|w| {
            if w.contains("sk-") || w.len() > 60 {
                "[removed]"
            } else {
                w
            }
        })
        .collect();
    redacted.join(" ").chars().take(300).collect()
}

fn wire(m: &Message) -> ChatMessage {
    match m.role {
        Role::System => ChatMessage::system(m.text.clone()),
        Role::User => ChatMessage::user(m.text.clone()),
        Role::Tool => ChatMessage::from(ToolResponse::new(
            m.call_id.clone().unwrap_or_default(),
            m.text.clone(),
        )),
        Role::Assistant if m.calls.is_empty() => ChatMessage::assistant(m.text.clone()),
        Role::Assistant => {
            let mut parts = Vec::new();
            if !m.text.is_empty() {
                parts.push(ContentPart::Text(m.text.clone()));
            }
            parts.extend(m.calls.iter().map(|c| {
                ContentPart::ToolCall(ToolCall {
                    call_id: c.id.clone(),
                    fn_name: c.name.clone(),
                    fn_arguments: c.arguments.clone(),
                    thought_signatures: None,
                })
            }));
            ChatMessage::assistant(MessageContent::from_parts(parts))
        }
    }
}

/// A model of any vendor `genai` speaks.
pub struct GenAi {
    client: Arc<Client>,
    model: String,
}

impl GenAi {
    /// `model` is the vendor's name for it; `key` its API key (kept out of every message); `endpoint` and `vendor` only to point at a
    /// service that speaks a known protocol at another address.
    #[must_use]
    pub fn new(
        model: &str,
        key: &str,
        endpoint: Option<&str>,
        vendor: Option<Vendor>,
    ) -> Result<Self, String> {
        Ok(Self {
            client: Arc::new(client(key, endpoint, vendor)?),
            model: model.to_owned(),
        })
    }
}

impl Model for GenAi {
    fn name(&self) -> &str {
        &self.model
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let client = self.client.clone();
        let model = self.model.clone();
        Box::pin(try_stream! {
            let mut chat = ChatRequest::new(request.messages.iter().map(wire).collect::<Vec<_>>());
            if !request.tools.is_empty() {
                chat = chat.with_tools(request.tools.iter().map(|t| Tool::new(t.name.clone()).with_description(t.description.clone()).with_schema(t.parameters.clone())).collect::<Vec<_>>());
            }
            let options = ChatOptions::default().with_max_tokens(request.max_output_tokens).with_capture_usage(true).with_capture_tool_calls(true);
            let mut stream = client.exec_chat_stream(model.as_str(), chat, Some(&options)).await.map_err(|e| ModelError::Provider(safe(&e)))?;
            while let Some(event) = stream.stream.next().await {
                match event.map_err(|e| ModelError::Provider(safe(&e)))? {
                    ChatStreamEvent::Chunk(chunk) if !chunk.content.is_empty() => yield ModelEvent::Delta(chunk.content),
                    ChatStreamEvent::End(end) => {
                        let usage = end.captured_usage.as_ref().map_or_else(Usage::default, |u| Usage {
                            input_tokens: u64::try_from(u.prompt_tokens.unwrap_or(0)).unwrap_or(0),
                            output_tokens: u64::try_from(u.completion_tokens.unwrap_or(0)).unwrap_or(0),
                        });
                        for c in end.captured_into_tool_calls().unwrap_or_default() {
                            yield ModelEvent::Call(KernelCall { id: c.call_id, name: c.fn_name, arguments: c.fn_arguments });
                        }
                        yield ModelEvent::Done(usage);
                        return;
                    }
                    _ => {}
                }
            }
        })
    }
}

/// Text to vectors by any vendor `genai` embeds with.
pub struct GenAiEmbedder {
    client: Arc<Client>,
    model: String,
}

impl GenAiEmbedder {
    #[must_use]
    pub fn new(
        model: &str,
        key: &str,
        endpoint: Option<&str>,
        vendor: Option<Vendor>,
    ) -> Result<Self, String> {
        Ok(Self {
            client: Arc::new(client(key, endpoint, vendor)?),
            model: model.to_owned(),
        })
    }
}

#[async_trait]
impl Embedder for GenAiEmbedder {
    fn model(&self) -> &str {
        &self.model
    }

    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        let answer = self
            .client
            .embed_batch(self.model.as_str(), texts.to_vec(), None)
            .await
            .map_err(|e| EmbedError(safe(&e)))?;
        Ok(answer
            .into_vectors()
            .into_iter()
            .map(loamz_agents_knowledge::normalize)
            .collect())
    }
}
