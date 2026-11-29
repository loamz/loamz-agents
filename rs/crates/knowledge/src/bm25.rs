//! Scoring a question against passages by their words, by the `bm25` library (Okapi BM25 with stemming and stop words). Built once over a
//! set of passages, then any number of questions are asked of it.

use bm25::{Language, SearchEngine, SearchEngineBuilder};

pub struct Keywords {
    engine: SearchEngine<u32>,
}

impl Keywords {
    /// An index over `passages`; a passage is known afterwards by its place in this list.
    #[must_use]
    pub fn new(passages: &[String]) -> Self {
        let engine =
            SearchEngineBuilder::<u32>::with_corpus(Language::English, passages.to_vec()).build();
        Self { engine }
    }

    /// The places of the best `limit` passages for `question`, best first, with their scores. Passages sharing no word with it are left out.
    #[must_use]
    pub fn search(&self, question: &str, limit: usize) -> Vec<(usize, f64)> {
        self.engine
            .search(question, limit)
            .into_iter()
            .filter(|r| r.score > 0.0)
            .map(|r| (r.document.id as usize, f64::from(r.score)))
            .collect()
    }
}
