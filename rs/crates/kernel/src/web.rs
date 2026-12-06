//! The contract for retrieving ranked public sources.

use async_trait::async_trait;
use serde::Serialize;

#[derive(Serialize)]
pub struct SearchHit {
    pub title: String,
    pub url: String,
    pub excerpt: String,
}

#[derive(Debug, thiserror::Error)]
#[error("web search is unavailable")]
pub struct SearchError;

#[async_trait]
pub trait SearchProvider: Send + Sync {
    async fn search(&self, query: &str, limit: u8) -> Result<Vec<SearchHit>, SearchError>;
}
