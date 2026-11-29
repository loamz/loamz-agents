//! Turning text into a vector of meaning. A vendor implements `Embedder`; nothing else names one.

use async_trait::async_trait;

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct EmbedError(pub String);

#[async_trait]
pub trait Embedder: Send + Sync {
    /// The name the vendor knows the model by; vectors of different models are never compared.
    fn model(&self) -> &str;

    /// One vector of length one for each text, in order.
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError>;
}
