//! Scoring a question against passages by their words (Okapi BM25): rare words count more, a word repeated counts less and less, and a
//! long passage does not win just by being long. About sixty lines of arithmetic written here, not a dependency: this runs inside the
//! process that holds the keys, so every line of third-party code in it has to earn its place.

use std::collections::HashMap;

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

/// A set of passages ready to be asked about.
pub struct Keywords {
    /// Per passage: how often each word is in it, and how many words it has.
    passages: Vec<(HashMap<String, u32>, usize)>,
    /// In how many passages each word is.
    document_frequency: HashMap<String, usize>,
    average_length: f64,
}

impl Keywords {
    /// An index over `passages`; a passage is known afterwards by its place in this list.
    #[must_use]
    pub fn new(passages: &[String]) -> Self {
        let mut counted = Vec::with_capacity(passages.len());
        let mut document_frequency: HashMap<String, usize> = HashMap::new();
        let mut total = 0usize;
        for p in passages {
            let words = tokens(p);
            total += words.len();
            let mut tf: HashMap<String, u32> = HashMap::new();
            for w in &words {
                *tf.entry(w.clone()).or_default() += 1;
            }
            for w in tf.keys() {
                *document_frequency.entry(w.clone()).or_default() += 1;
            }
            counted.push((tf, words.len()));
        }
        #[allow(clippy::cast_precision_loss)]
        let average_length = if counted.is_empty() {
            0.0
        } else {
            total as f64 / counted.len() as f64
        };
        Self {
            passages: counted,
            document_frequency,
            average_length,
        }
    }

    #[allow(clippy::cast_precision_loss)]
    fn score(&self, question: &[String], index: usize) -> f64 {
        let (tf, length) = &self.passages[index];
        let n = self.passages.len() as f64;
        question
            .iter()
            .filter_map(|w| {
                let f = f64::from(*tf.get(w)?);
                let df = *self.document_frequency.get(w)? as f64;
                let idf = ((n - df + 0.5) / (df + 0.5)).ln_1p();
                let norm = 1.0 - B + B * (*length as f64) / self.average_length.max(1.0);
                Some(idf * f * (K1 + 1.0) / (f + K1 * norm))
            })
            .sum()
    }

    /// The places of the best `limit` passages for `question`, best first, with their scores. Passages sharing no word with it are left out.
    #[must_use]
    pub fn search(&self, question: &str, limit: usize) -> Vec<(usize, f64)> {
        let words = tokens(question);
        let mut scored: Vec<(usize, f64)> = (0..self.passages.len())
            .map(|i| (i, self.score(&words, i)))
            .filter(|(_, s)| *s > 0.0)
            .collect();
        if scored.len() > limit {
            scored.select_nth_unstable_by(limit, |a, b| b.1.total_cmp(&a.1));
            scored.truncate(limit);
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored
    }
}
