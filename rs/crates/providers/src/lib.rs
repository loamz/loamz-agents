//! The model vendors. One adapter over the `genai` library (`OpenAI`, `Anthropic`, `Gemini` and others behind one client) gives each of them as
//! a `Model` of the kernel and an `Embedder` of the knowledge crate; nothing else in the server names a vendor.

pub mod genai_adapter;

pub use genai_adapter::{GenAi, GenAiEmbedder};
