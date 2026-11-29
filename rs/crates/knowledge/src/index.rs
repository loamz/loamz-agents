//! Finding passages is one capability with several engines behind it: the contract is here, the engines are adapters. `PostgreSQL` ranks words
//! with `tsvector` and meaning with `pgvector`, `SQLite` with `FTS5`, a small collection can be scored in memory; to a caller they are all "search
//! these passages". Fusing the two answers into one ranking is written once, above the contract, so no engine has to know about it.

use std::collections::HashMap;

use async_trait::async_trait;

use crate::{Keywords, best_by_meaning, reciprocal_rank_fusion};

/// A passage that matched, by its id, and how well (a score is only comparable with others of the same engine and kind).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub chunk: String,
    pub score: f64,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct IndexError(pub String);

/// The engine that finds passages of a collection. Adapters: in memory (here), and one per database in the stores.
#[async_trait]
pub trait PassageIndex: Send + Sync {
    /// The best passages for the words of `question`, best first.
    async fn by_words(
        &self,
        collection: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError>;

    /// The best passages for the meaning of `question` (its embedding), best first.
    async fn by_meaning(
        &self,
        collection: &str,
        question: &[f32],
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError>;
}

/// Words and meaning together: each engine answers for itself and the two rankings are fused. A passage near the top of both wins.
pub async fn hybrid(
    index: &dyn PassageIndex,
    collection: &str,
    question: &str,
    embedding: &[f32],
    limit: usize,
) -> Result<Vec<Hit>, IndexError> {
    // More from each than asked for, so a passage that is second in one and first in the other is not lost.
    let wide = limit.saturating_mul(3).max(limit);
    let words = index.by_words(collection, question, wide).await?;
    let meaning = index.by_meaning(collection, embedding, wide).await?;
    let fused = reciprocal_rank_fusion(&[
        words.iter().map(|h| h.chunk.clone()).collect(),
        meaning.iter().map(|h| h.chunk.clone()).collect(),
    ]);
    Ok(fused
        .into_iter()
        .take(limit)
        .map(|(chunk, score)| Hit { chunk, score })
        .collect())
}

/// One passage of a collection held in memory.
#[derive(Clone, Debug)]
pub struct Passage {
    pub id: String,
    pub text: String,
    pub embedding: Vec<f32>,
}

/// Scores whole collections in memory (BM25 for words, cosine for meaning). Right for a collection of up to tens of thousands of passages
/// and for tests; a database engine takes over when that is too small.
pub struct InMemory {
    collections: HashMap<String, (Vec<Passage>, Keywords)>,
}

impl InMemory {
    #[must_use]
    pub fn new(collections: impl IntoIterator<Item = (String, Vec<Passage>)>) -> Self {
        let collections = collections
            .into_iter()
            .map(|(name, passages)| {
                let texts: Vec<String> = passages.iter().map(|p| p.text.clone()).collect();
                let keywords = Keywords::new(&texts);
                (name, (passages, keywords))
            })
            .collect();
        Self { collections }
    }
}

#[async_trait]
impl PassageIndex for InMemory {
    async fn by_words(
        &self,
        collection: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError> {
        let Some((passages, keywords)) = self.collections.get(collection) else {
            return Ok(vec![]);
        };
        Ok(keywords
            .search(question, limit)
            .into_iter()
            .map(|(i, score)| Hit {
                chunk: passages[i].id.clone(),
                score,
            })
            .collect())
    }

    async fn by_meaning(
        &self,
        collection: &str,
        question: &[f32],
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError> {
        let Some((passages, _)) = self.collections.get(collection) else {
            return Ok(vec![]);
        };
        let vectors: Vec<Vec<f32>> = passages.iter().map(|p| p.embedding.clone()).collect();
        Ok(best_by_meaning(question, &vectors, limit)
            .into_iter()
            .map(|(i, score)| Hit {
                chunk: passages[i].id.clone(),
                score,
            })
            .collect())
    }
}
