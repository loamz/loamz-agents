//! Scoring a question against passages by their words (Okapi BM25): rare words count more, a word repeated counts less and less, and a
//! long passage does not win just by being long. About sixty lines of arithmetic written here, not a dependency: this runs inside the
//! process that holds the keys, so every line of third-party code in it has to earn its place.
//!
//! Passages are fed one at a time and their text is not kept: only the counts of the question's words in the passages that have any,
//! so a large collection costs memory by its matches, not its size.

const K1: f64 = 1.2;
const B: f64 = 0.75;

/// Lower-cased words of letters and digits.
#[must_use]
pub fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// One question being asked of passages as they come.
pub struct Bm25<K> {
    words: Vec<String>,
    /// For each word of the question, in how many passages it is.
    document_frequency: Vec<usize>,
    /// The passages with at least one of the words: how often each is there, and how long the passage is.
    matched: Vec<(K, Vec<u32>, usize)>,
    passages: usize,
    total_length: usize,
}

impl<K> Bm25<K> {
    #[must_use]
    pub fn new(question: &str) -> Self {
        let mut words = tokens(question);
        words.sort_unstable();
        words.dedup();
        Self {
            document_frequency: vec![0; words.len()],
            words,
            matched: Vec::new(),
            passages: 0,
            total_length: 0,
        }
    }

    pub fn add(&mut self, passage: K, text: &str) {
        let mut counts = vec![0u32; self.words.len()];
        let mut length = 0;
        for token in tokens(text) {
            length += 1;
            if let Ok(at) = self.words.binary_search(&token) {
                counts[at] += 1;
            }
        }
        self.passages += 1;
        self.total_length += length;
        if counts.iter().all(|c| *c == 0) {
            return;
        }
        for (frequency, count) in self.document_frequency.iter_mut().zip(&counts) {
            *frequency += usize::from(*count > 0);
        }
        self.matched.push((passage, counts, length));
    }

    /// The best `limit` passages, best first, with their scores. Passages sharing no word with the question are left out.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn best(self, limit: usize) -> Vec<(K, f64)> {
        let n = self.passages as f64;
        let average = (self.total_length as f64 / n.max(1.0)).max(1.0);
        let idf: Vec<f64> = self
            .document_frequency
            .iter()
            .map(|df| ((n - *df as f64 + 0.5) / (*df as f64 + 0.5)).ln_1p())
            .collect();
        let mut scored: Vec<(K, f64)> = self
            .matched
            .into_iter()
            .map(|(passage, counts, length)| {
                let norm = 1.0 - B + B * (length as f64) / average;
                let score = counts
                    .iter()
                    .zip(&idf)
                    .map(|(count, idf)| {
                        let f = f64::from(*count);
                        idf * f * (K1 + 1.0) / (f + K1 * norm)
                    })
                    .sum();
                (passage, score)
            })
            .collect();
        if scored.len() > limit {
            scored.select_nth_unstable_by(limit, |a, b| b.1.total_cmp(&a.1));
            scored.truncate(limit);
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored
    }
}
