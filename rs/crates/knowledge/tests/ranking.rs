//! The pieces of finding passages, each on its own.
#![allow(clippy::expect_used, clippy::float_cmp)]

use loamz_agents_knowledge::{
    Chunker, Keywords, best_by_meaning, cosine, normalize, reciprocal_rank_fusion, vector,
};

#[test]
fn text_is_packed_by_paragraph_cut_at_sentences_when_too_long_and_neighbours_share_a_unit() {
    let chunker = Chunker {
        max_chars: 60,
        overlap_units: 1,
    };
    let text = "# Title\n\nShort paragraph.\n\nOne sentence here. Another sentence follows. A third one ends it. And a fourth comes after that.";
    let chunks = chunker.chunks(text);
    assert!(chunks.len() >= 3, "{chunks:?}");
    assert!(
        chunks.iter().all(|c| c.text.chars().count() <= 70),
        "{chunks:?}"
    );
    assert_eq!(
        chunks.iter().map(|c| c.position).collect::<Vec<_>>(),
        (0..chunks.len()).collect::<Vec<_>>()
    );
    assert!(chunks[0].text.starts_with("# Title"));
    // The last unit of a chunk is the first of the next.
    let first_of_second = chunks[1].text.split("\n\n").next().expect("a unit");
    assert!(chunks[0].text.ends_with(first_of_second), "{chunks:?}");
    assert!(Chunker::default().chunks("  \n\n ").is_empty());
    assert_eq!(Chunker::default().chunks("One paragraph only.").len(), 1);
}

#[test]
fn a_question_finds_the_passages_with_its_words_best_first() {
    let passages: Vec<String> = [
        "The rabbit munched the orange carrot.",
        "The snake hugged the green lizard.",
        "The hedgehog impaled the orange orange.",
    ]
    .map(String::from)
    .to_vec();
    let found = Keywords::new(&passages).search("orange", 3);
    assert_eq!(
        found.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        vec![2, 0],
        "the passage with the word twice first; the one without it left out"
    );
    assert!(Keywords::new(&passages).search("zebra", 3).is_empty());
}

#[test]
fn vectors_compare_by_meaning_and_the_best_k_come_without_sorting_everything() {
    let a = normalize(vec![1.0, 1.0, 0.0]);
    let b = normalize(vec![2.0, 2.0, 0.0]);
    let c = normalize(vec![0.0, 0.0, 5.0]);
    assert!((cosine(&a, &b) - 1.0).abs() < 1e-6);
    assert!(cosine(&a, &c).abs() < 1e-6);
    assert_eq!(cosine(&a, &[1.0]), -1.0);
    assert_eq!(vector::from_bytes(&vector::to_bytes(&a)), a);
    assert_eq!(normalize(vec![0.0, 0.0]), vec![0.0, 0.0]);
    let all = vec![
        c.clone(),
        normalize(vec![1.0, 0.2, 0.0]),
        b.clone(),
        normalize(vec![0.5, 1.0, 0.0]),
    ];
    let best = best_by_meaning(&a, &all, 2);
    assert_eq!(best.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![2, 3]);
}

#[test]
fn two_rankings_become_one_and_agreement_wins() {
    let fused = reciprocal_rank_fusion(&[vec!["a", "b", "c"], vec!["b", "c", "d"]]);
    let order: Vec<_> = fused.iter().map(|(i, _)| *i).collect();
    assert_eq!(
        order[0], "b",
        "second in one and first in the other beats first in one only: {order:?}"
    );
    assert_eq!(order.len(), 4);
}
