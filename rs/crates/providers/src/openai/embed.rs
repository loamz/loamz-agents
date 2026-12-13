//! Text to vectors.

use loamz_agents_knowledge::EmbedError;
use serde::Deserialize;
use serde_json::json;

use super::send::refusal;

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

    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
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
