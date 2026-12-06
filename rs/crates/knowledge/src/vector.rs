//! Vectors of meaning: length one, so that the dot product is the cosine and a comparison is one pass.

use std::{cmp::Ordering, collections::BinaryHeap};

/// The vector scaled to length one (a vector of zeros stays zeros).
#[must_use]
pub fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

/// How alike two vectors of length one are, from -1 to 1. Vectors of different lengths are not alike at all.
#[must_use]
pub fn cosine(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() {
        return -1.0;
    }
    a.iter()
        .zip(b)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum()
}

/// A vector as bytes (little-endian floats) for a database column, and back.
#[must_use]
pub fn to_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[must_use]
pub fn from_bytes(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// The `limit` passages most like a question among those offered one at a time: a heap of that size, so memory does not grow with
/// the collection (`O(n log k)`).
pub struct Nearest<K> {
    question: Vec<f32>,
    limit: usize,
    /// The worst of the best on top.
    best: BinaryHeap<Candidate<K>>,
}

struct Candidate<K> {
    score: f64,
    /// Earlier passages win ties.
    order: usize,
    passage: K,
}

impl<K> PartialEq for Candidate<K> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl<K> Eq for Candidate<K> {}
impl<K> PartialOrd for Candidate<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<K> Ord for Candidate<K> {
    /// Greater is worse, so the heap's top is the one to give up first.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then(self.order.cmp(&other.order))
    }
}

impl<K> Nearest<K> {
    #[must_use]
    pub fn new(question: &[f32], limit: usize) -> Self {
        Self {
            question: question.to_vec(),
            limit,
            best: BinaryHeap::new(),
        }
    }

    pub fn add(&mut self, order: usize, passage: K, vector: &[f32]) {
        let score = cosine(&self.question, vector);
        if score <= 0.0 || self.limit == 0 {
            return;
        }
        self.best.push(Candidate {
            score,
            order,
            passage,
        });
        if self.best.len() > self.limit {
            self.best.pop();
        }
    }

    /// Best first, with the cosine of each.
    #[must_use]
    pub fn best(self) -> Vec<(K, f64)> {
        self.best
            .into_sorted_vec()
            .into_iter()
            .map(|c| (c.passage, c.score))
            .collect()
    }
}
