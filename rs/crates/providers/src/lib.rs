//! The services the server asks over HTTP: the model vendors, and the document reader (`reader`).
//! The model vendors. Each is a thin client over the vendor's own REST API (`reqwest`, `serde`: nothing else touches a key or a prompt),
//! given as a `Model` of the kernel and an `Embedder` of the knowledge crate. Nothing else in the server names a vendor. A client that sees
//! every secret and every question is code we read and test ourselves, not a dependency we hope is safe.

pub mod openai;
pub mod reader;
pub mod voice;

pub use openai::{OpenAi, OpenAiEmbedder};
pub use reader::HttpReader;
pub use voice::{OpenAiVoice, VoiceModels};
