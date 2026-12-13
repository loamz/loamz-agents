//! The request as `OpenAI` wants it. It borrows the conversation and is written straight to bytes: a long conversation with pictures is
//! not copied again and again on the way.

use std::{borrow::Cow, collections::HashMap};

use base64::{display::Base64Display, engine::general_purpose::STANDARD};
use loamz_agents_kernel::{Attachment, Message, ModelRequest, Original, Role, ToolSpec};
use serde::{Serialize, Serializer};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    stream: bool,
    /// Nothing is kept by the vendor: each request carries the whole conversation.
    store: bool,
    max_output_tokens: u32,
    /// Sends the requests of a conversation to where its beginning was read before, and keeps conversations apart.
    #[serde(skip_serializing_if = "str::is_empty")]
    prompt_cache_key: &'a str,
    input: Vec<Item<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Function<'a>>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Item<'a> {
    Said {
        role: &'static str,
        content: Content<'a>,
    },
    Call {
        r#type: &'static str,
        call_id: &'a str,
        name: Cow<'a, str>,
        arguments: String,
    },
    Answer {
        r#type: &'static str,
        call_id: &'a str,
        output: Content<'a>,
    },
    AsItWas(&'a Value),
}

#[derive(Serialize)]
#[serde(untagged)]
enum Content<'a> {
    Text(&'a str),
    Parts(Vec<Part<'a>>),
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum Part<'a> {
    #[serde(rename = "input_text")]
    Text { text: &'a str },
    #[serde(rename = "input_image")]
    Image { image_url: DataUrl<'a> },
    #[serde(rename = "input_file")]
    File {
        filename: &'a str,
        file_data: DataUrl<'a>,
    },
}

#[derive(Serialize)]
struct Function<'a> {
    r#type: &'static str,
    name: Cow<'a, str>,
    description: &'a str,
    parameters: &'a Value,
    strict: bool,
}

/// A file inside the request.
struct DataUrl<'a>(&'a Attachment);

impl Serialize for DataUrl<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(&format_args!(
            "data:{};base64,{}",
            self.0.media_type,
            Base64Display::new(&self.0.bytes, &STANDARD)
        ))
    }
}

/// `OpenAI` function names do not allow the dots in a qualified MCP name.
fn wire_name(name: &str) -> Cow<'_, str> {
    if name.starts_with("mcp.") {
        let digest = format!("{:x}", Sha256::digest(name.as_bytes()));
        Cow::Owned(format!("mcp_{}", &digest[..60]))
    } else {
        Cow::Borrowed(name)
    }
}

/// The names that were changed on the way out, to change them back.
pub(super) fn aliases(tools: &[ToolSpec]) -> HashMap<String, String> {
    tools
        .iter()
        .filter_map(|t| match wire_name(&t.name) {
            Cow::Owned(wire) => Some((wire, t.name.clone())),
            Cow::Borrowed(_) => None,
        })
        .collect()
}

/// Text alone, or the text followed by what is attached to it.
fn content(message: &Message) -> Content<'_> {
    if message.attachments.is_empty() {
        return Content::Text(&message.text);
    }
    let text = (!message.text.is_empty()).then_some(Part::Text {
        text: &message.text,
    });
    let files = message.attachments.iter().map(|a| {
        if a.media_type.starts_with("image/") {
            Part::Image {
                image_url: DataUrl(a),
            }
        } else {
            Part::File {
                filename: &a.name,
                file_data: DataUrl(a),
            }
        }
    });
    Content::Parts(text.into_iter().chain(files).collect())
}

/// The answer as `model` gave it, if it did.
fn original<'a>(message: &'a Message, model: &str) -> Option<&'a Original> {
    message.original.as_ref().filter(|o| o.model == model)
}

/// Whether anything in a conversation would be sent back to `model` as it was.
pub(super) fn has_originals(model: &str, request: &ModelRequest) -> bool {
    request
        .messages
        .iter()
        .any(|m| original(m, model).is_some())
}

/// What an answer was, when its text and calls do not say it all: thoughts go back where they were, and text with the part it played.
pub(super) fn keep(model: &str, items: Vec<Value>) -> Option<Original> {
    let thought = |item: &Value| item["type"] == "reasoning";
    // A thought that is not sealed into the item is only the name of something that the vendor did not keep.
    let sealed = |item: &Value| {
        item["encrypted_content"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    };
    let more = items.iter().any(|i| thought(i) || i["phase"].is_string());
    let whole = items.iter().all(|i| !thought(i) || sealed(i));
    (more && whole).then(|| Original {
        model: model.to_owned(),
        items,
    })
}

/// One message: a turn that called tools is its words and then one item per call.
fn items(message: &Message) -> Vec<Item<'_>> {
    match message.role {
        Role::Tool => vec![Item::Answer {
            r#type: "function_call_output",
            call_id: message.call_id.as_deref().unwrap_or_default(),
            output: content(message),
        }],
        Role::Assistant => {
            let said =
                (!message.text.is_empty() || message.calls.is_empty()).then_some(Item::Said {
                    role: "assistant",
                    content: Content::Text(&message.text),
                });
            let calls = message.calls.iter().map(|c| Item::Call {
                r#type: "function_call",
                call_id: &c.id,
                name: wire_name(&c.name),
                arguments: c.arguments.to_string(),
            });
            said.into_iter().chain(calls).collect()
        }
        role => vec![Item::Said {
            role: role.as_str(),
            content: content(message),
        }],
    }
}

/// The request. With `originals`, the model gets its own answers back as they were.
pub(super) fn body(
    model: &str,
    request: &ModelRequest,
    originals: bool,
) -> Result<Vec<u8>, serde_json::Error> {
    let input = request.messages.iter().flat_map(|message| {
        match original(message, model).filter(|_| originals) {
            Some(original) => original.items.iter().map(Item::AsItWas).collect(),
            None => items(message),
        }
    });
    serde_json::to_vec(&Body {
        model,
        stream: true,
        store: false,
        max_output_tokens: request.max_output_tokens,
        prompt_cache_key: &request.conversation,
        input: input.collect(),
        tools: request
            .tools
            .iter()
            .map(|t| Function {
                r#type: "function",
                name: wire_name(&t.name),
                description: &t.description,
                parameters: &t.parameters,
                strict: false,
            })
            .collect(),
    })
}
