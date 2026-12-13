//! Two rankings of the same passages (by words, by meaning) made one without having to compare their scores, which are not on one scale:
//! reciprocal rank fusion. A passage near the top of either list rises; one near the top of both rises most.

use std::{collections::HashMap, hash::Hash};

/// The usual constant: how much the very top of a list is worth over the rest of its first few.
const RANK_OFFSET: f64 = 60.0;

/// Fuses ranked lists (each best first) into one list of `(item, score)`, best first. Of items that score the same, the one met first
/// (in the first list, then in the next) comes first.
#[must_use]
pub fn reciprocal_rank_fusion<T: Clone + Eq + Hash>(lists: &[Vec<T>]) -> Vec<(T, f64)> {
    let mut fused: Vec<(T, f64)> = Vec::new();
    let mut positions: HashMap<&T, usize> = HashMap::new();
    for list in lists {
        for (rank, item) in list.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let contribution = 1.0 / (RANK_OFFSET + rank as f64 + 1.0);
            let index = *positions.entry(item).or_insert_with(|| {
                fused.push((item.clone(), 0.0));
                fused.len() - 1
            });
            fused[index].1 += contribution;
        }
    }
    fused.sort_by(|a, b| b.1.total_cmp(&a.1));
    fused
}
