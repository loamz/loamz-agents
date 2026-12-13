//! Scoring a question against passages by their words (Okapi BM25): rare words count more, a word repeated counts less and less, and a
//! long passage does not win just by being long. A few lines of arithmetic written here, not a dependency: this runs inside the
//! process that holds the keys, so every line of third-party code in it has to earn its place.
//!
//! Passages are fed one at a time and their text is not kept: only the counts of the question's words in the passages that have any,
//! so a large collection costs memory by its matches, not its size. An engine that can count words itself feeds only the passages
//! that have one, and gets the same scores.

const K1: f64 = 1.2;
const B: f64 = 0.75;

/// From this many passages on, a question is asked without the words that are almost everywhere.
const LARGE: usize = 1000;
/// "Almost everywhere" is more than one passage in this many.
const COMMON_IN: usize = 4;

/// Lower-cased words of letters and digits.
#[must_use]
pub fn tokens(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for_each_word(text, |word| words.push(word.to_owned()));
    words
}

/// Gives each word of a text, in lower case, to `take`. A search reads millions of words, so the memory of one is used for the next.
fn for_each_word(text: &str, mut take: impl FnMut(&str)) {
    let mut lower = String::new();
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        if word.is_ascii() {
            lower.clear();
            lower.push_str(word);
            lower.make_ascii_lowercase();
            take(&lower);
        } else {
            take(&word.to_lowercase());
        }
    }
}

/// The words of a text, each once and in order.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    let mut words = tokens(text);
    words.sort_unstable();
    words.dedup();
    words
}

/// What a collection says about the words of a question.
#[derive(Clone, Debug, Default)]
pub struct Statistics {
    /// How many passages there are.
    pub passages: usize,
    /// How many words they have together.
    pub total_length: usize,
    /// For each word of the question, in how many passages it is.
    pub document_frequency: Vec<usize>,
}

impl Statistics {
    /// Which words of the question count. In a large collection a word that is almost everywhere hardly changes the ranking and costs
    /// reading almost everything, so it is left out, unless the question has no other word that is found.
    #[must_use]
    pub fn telling(&self) -> Vec<bool> {
        let common = |frequency: usize| frequency * COMMON_IN > self.passages;
        let found_rare = self
            .document_frequency
            .iter()
            .any(|frequency| *frequency > 0 && !common(*frequency));
        self.document_frequency
            .iter()
            .map(|frequency| self.passages < LARGE || !found_rare || !common(*frequency))
            .collect()
    }

    /// How much each word of the question is worth: more the rarer it is, nothing when it is left out.
    #[allow(clippy::cast_precision_loss)]
    fn weights(&self) -> Vec<f64> {
        let passages = self.passages as f64;
        self.document_frequency
            .iter()
            .zip(self.telling())
            .map(|(frequency, telling)| {
                if telling {
                    let frequency = *frequency as f64;
                    ((passages - frequency + 0.5) / (frequency + 0.5)).ln_1p()
                } else {
                    0.0
                }
            })
            .collect()
    }

    #[allow(clippy::cast_precision_loss)]
    fn average_length(&self) -> f64 {
        (self.total_length as f64 / (self.passages as f64).max(1.0)).max(1.0)
    }
}

/// A passage with at least one of the question's words.
struct Matched<K> {
    passage: K,
    /// How often each word of the question is in it.
    counts: Vec<u32>,
    length: usize,
}

/// One question being asked of passages as they come.
pub struct Bm25<K> {
    words: Vec<String>,
    statistics: Statistics,
    matched: Vec<Matched<K>>,
}

impl<K: Ord> Bm25<K> {
    /// A scorer that counts as the passages come: every passage of the collection has to be given to `add`.
    #[must_use]
    pub fn new(question: &str) -> Self {
        let words = words(question);
        let statistics = Statistics {
            document_frequency: vec![0; words.len()],
            ..Statistics::default()
        };
        Self::counted(words, statistics)
    }

    /// A scorer for a collection whose words are already counted: only passages with one of the `words` have to be given, to
    /// `add_counted`.
    #[must_use]
    pub fn counted(words: Vec<String>, statistics: Statistics) -> Self {
        Self {
            words,
            statistics,
            matched: Vec::new(),
        }
    }

    pub fn add(&mut self, passage: K, text: &str) {
        let (counts, length) = self.count(text);
        self.statistics.passages += 1;
        self.statistics.total_length += length;
        for (frequency, count) in self.statistics.document_frequency.iter_mut().zip(&counts) {
            *frequency += usize::from(*count > 0);
        }
        self.keep(passage, counts, length);
    }

    /// Adds a passage that is in the statistics the scorer was made with.
    pub fn add_counted(&mut self, passage: K, text: &str) {
        let (counts, length) = self.count(text);
        self.keep(passage, counts, length);
    }

    /// How often each word of the question is in a text, and how many words the text has.
    fn count(&self, text: &str) -> (Vec<u32>, usize) {
        let mut counts = vec![0; self.words.len()];
        let mut length = 0;
        for_each_word(text, |word| {
            length += 1;
            if let Ok(at) = self.words.binary_search_by(|w| w.as_str().cmp(word)) {
                counts[at] += 1;
            }
        });
        (counts, length)
    }

    fn keep(&mut self, passage: K, counts: Vec<u32>, length: usize) {
        if counts.iter().any(|count| *count > 0) {
            self.matched.push(Matched {
                passage,
                counts,
                length,
            });
        }
    }

    /// The best `limit` passages, best first, with their scores. Passages sharing no word with the question are left out. Of passages
    /// that score the same, the lower `K` comes first, so the answer does not depend on the order they came in.
    #[must_use]
    pub fn best(self, limit: usize) -> Vec<(K, f64)> {
        let weights = self.statistics.weights();
        let average_length = self.statistics.average_length();
        let mut scored: Vec<(K, f64)> = self
            .matched
            .into_iter()
            .map(|matched| {
                let score = score(&matched, &weights, average_length);
                (matched.passage, score)
            })
            .filter(|(_, score)| *score > 0.0)
            .collect();

        let best_first =
            |a: &(K, f64), b: &(K, f64)| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0));
        if scored.len() > limit {
            scored.select_nth_unstable_by(limit, best_first);
            scored.truncate(limit);
        }
        scored.sort_by(best_first);
        scored
    }
}

#[allow(clippy::cast_precision_loss)]
fn score<K>(matched: &Matched<K>, weights: &[f64], average_length: f64) -> f64 {
    let norm = 1.0 - B + B * (matched.length as f64) / average_length;
    matched
        .counts
        .iter()
        .zip(weights)
        .map(|(count, weight)| {
            let count = f64::from(*count);
            weight * count * (K1 + 1.0) / (count + K1 * norm)
        })
        .sum()
}
