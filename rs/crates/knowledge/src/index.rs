//! Finding passages is one capability with several engines behind it: the contract is here, the engines are adapters. `PostgreSQL` can find
//! them with indexes, any database by reading the collection, and a small collection can be held in memory; to a caller they are all
//! "search these passages", and they give the same answer. Fusing the two rankings into one is written once, above the contract, so no
//! engine has to know about it.

use std::collections::HashMap;

use async_trait::async_trait;
use futures_util::future::try_join;

use crate::{Bm25, Nearest, reciprocal_rank_fusion};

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
    let (words, meaning) = try_join(
        index.by_words(collection, question, wide),
        index.by_meaning(collection, embedding, wide),
    )
    .await?;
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

/// Scores collections held in memory (BM25 for words, cosine for meaning): for tests and small sets. The stores' adapter feeds the
/// same scorers from the database.
pub struct InMemory {
    collections: HashMap<String, Vec<Passage>>,
}

impl InMemory {
    #[must_use]
    pub fn new(collections: impl IntoIterator<Item = (String, Vec<Passage>)>) -> Self {
        Self {
            collections: collections.into_iter().collect(),
        }
    }

    fn passages(&self, collection: &str) -> &[Passage] {
        self.collections.get(collection).map_or(&[], Vec::as_slice)
    }
}

fn hits(found: Vec<(&str, f64)>) -> Vec<Hit> {
    found
        .into_iter()
        .map(|(chunk, score)| Hit {
            chunk: chunk.to_owned(),
            score,
        })
        .collect()
}

#[async_trait]
impl PassageIndex for InMemory {
    async fn by_words(
        &self,
        collection: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError> {
        let mut scorer = Bm25::new(question);
        for passage in self.passages(collection) {
            scorer.add(passage.id.as_str(), &passage.text);
        }
        Ok(hits(scorer.best(limit)))
    }

    async fn by_meaning(
        &self,
        collection: &str,
        question: &[f32],
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError> {
        let mut nearest = Nearest::new(question, limit);
        for (order, passage) in self.passages(collection).iter().enumerate() {
            nearest.add(order, passage.id.as_str(), &passage.embedding);
        }
        Ok(hits(nearest.best()))
    }
}
