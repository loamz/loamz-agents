//! Two rankings of the same passages (by words, by meaning) made one without having to compare their scores, which are not on one scale:
//! reciprocal rank fusion. A passage near the top of either list rises; one near the top of both rises most.

use std::{collections::HashMap, hash::Hash};

/// The usual constant: how much the very top of a list is worth over the rest of its first few.
const K: f64 = 60.0;

/// Fuses ranked lists (each best first) into one list of `(item, score)`, best first.
#[must_use]
pub fn reciprocal_rank_fusion<T: Clone + Eq + Hash>(lists: &[Vec<T>]) -> Vec<(T, f64)> {
    let mut score: HashMap<T, f64> = HashMap::new();
    for list in lists {
        for (rank, item) in list.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let add = 1.0 / (K + rank as f64 + 1.0);
            *score.entry(item.clone()).or_default() += add;
        }
    }
    let mut out: Vec<_> = score.into_iter().collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}
