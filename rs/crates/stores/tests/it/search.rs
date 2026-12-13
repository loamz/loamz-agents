//! Searching a collection gives the same passages whichever way the database finds them.

use std::collections::{HashMap, HashSet};

use loamz_agents_knowledge::Chunk;
use loamz_agents_stores::{Db, IndexedDocument, Knowledge, Saved, Search};

const WORKSPACE: &str = "w";
const PERSON: &str = "ada";
const MODEL: &str = "small";
const VOLUME: &str = "reports";
/// Enough passages (with those in `PASSAGES`) for the words that are almost everywhere to be left out of a question.
const DOCUMENTS: usize = 30;
const PASSAGES: usize = 50;
const DIMENSIONS: usize = 16;

/// The same numbers on every run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).expect("31 bits") % end
    }

    /// Like words in a language: a few are in most passages, most are in a few.
    fn word(&mut self) -> String {
        let rank = self.below(400) * self.below(400) * self.below(400) / (400 * 400);
        format!("word{rank}")
    }

    fn text(&mut self, words: usize) -> String {
        (0..words)
            .map(|_| self.word())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Numbers that 16 bits hold exactly, so that both ways compare the same vectors, and few enough of them that some passages are
    /// equally near.
    fn vector(&mut self) -> Vec<f32> {
        (0..DIMENSIONS)
            .map(|_| f32::from(u8::try_from(self.below(9)).expect("below 9")) / 8.0 - 0.5)
            .collect()
    }

    fn document(&mut self, name: &str, model: &str, volume: &str) -> IndexedDocument {
        let chunks = (0..PASSAGES)
            .map(|position| {
                let words = 10 + self.below(60);
                let text = self.text(words);
                (
                    Chunk {
                        position,
                        text,
                        page: None,
                    },
                    self.vector(),
                )
            })
            .collect();
        IndexedDocument {
            source: name.into(),
            content_hash: name.into(),
            volume: volume.into(),
            file_path: if volume.is_empty() {
                String::new()
            } else {
                name.into()
            },
            model: model.into(),
            chunks,
        }
    }
}

async fn collection(knowledge: &Knowledge, name: &str) -> String {
    let made = knowledge.create(WORKSPACE, PERSON, name).await;
    let Saved::Done(collection) = made.expect("create") else {
        panic!("the name is taken");
    };
    collection.id
}

async fn save(knowledge: &Knowledge, collection: &str, documents: &[IndexedDocument]) {
    knowledge
        .replace_documents(WORKSPACE, PERSON, collection, documents)
        .await
        .expect("save")
        .expect("the collection is there");
}

/// What a search finds, as text and score.
async fn found(
    knowledge: &Knowledge,
    collection: &str,
    question: &str,
    embedding: &[f32],
    files: &HashMap<String, HashSet<String>>,
) -> Vec<(String, String, f64)> {
    let query = Search {
        model: MODEL,
        question,
        embedding,
        limit: 8,
        files,
    };
    knowledge
        .search(WORKSPACE, collection, query)
        .await
        .expect("search")
        .into_iter()
        .map(|passage| (passage.source, passage.text, passage.score))
        .collect()
}

async fn assert_same_answers(
    db: &Db,
    indexed: &Knowledge,
    collection: &str,
    numbers: &mut Numbers,
) {
    let scan = Knowledge::without_index(db.clone());
    let reads_all: HashSet<String> = (0..DOCUMENTS + 2).map(|n| format!("file{n}")).collect();
    let reads_some: HashSet<String> = (0..DOCUMENTS / 2).map(|n| format!("file{n}")).collect();
    let long_word = "x".repeat(300);

    let mut questions: Vec<String> = (2..14).map(|n| numbers.text(n / 2)).collect();
    questions.extend([
        "word0 word1".into(),
        "word0 nowhere".into(),
        "Straße ÉCOLE".into(),
        format!("word3 {long_word}"),
        "nowhere".into(),
        "?".into(),
    ]);

    let readable = [&reads_all, &reads_some, &HashSet::new()];
    for (question, readable) in questions.iter().zip(readable.into_iter().cycle()) {
        let embedding = numbers.vector();
        let files = HashMap::from([(VOLUME.to_owned(), readable.clone())]);
        let expected = found(&scan, collection, question, &embedding, &files).await;
        let answer = found(indexed, collection, question, &embedding, &files).await;
        assert_eq!(answer, expected, "{question:?}, {} files", readable.len());
        assert!(!answer.is_empty(), "something is always near in meaning");
    }
}

#[tokio::test]
async fn an_index_finds_the_same_passages_as_reading_the_whole_collection() {
    let db = crate::db().await;
    let scan = Knowledge::without_index(db.clone());
    let mut numbers = Numbers(7);

    // Every third document is the collection's own, the others came from files; two were embedded with another model.
    let mut documents: Vec<IndexedDocument> = (0..DOCUMENTS)
        .map(|n| {
            let volume = if n % 3 == 0 { "" } else { VOLUME };
            let model = if n % 14 == 1 { "other" } else { MODEL };
            numbers.document(&format!("file{n}"), model, volume)
        })
        .collect();
    documents[0].chunks[0].0.text = "Die straße zur école".into();
    documents[1].chunks[0].0.text = format!("word3 {}", "x".repeat(300));
    documents[2].chunks[0].0.text = format!("word3 {}y", "x".repeat(299));

    let main = collection(&scan, "main").await;
    let other = collection(&scan, "other").await;
    save(&scan, &main, &documents).await;
    save(&scan, &other, &[numbers.document("file0", MODEL, "")]).await;

    // Kept before there was an index: opening fills it in.
    let indexed = Knowledge::open(db.clone()).await.expect("open");
    assert_eq!(
        indexed.is_indexed(),
        std::env::var("LOAMZ_TEST_POSTGRES").is_ok(),
        "the tests on PostgreSQL need pgvector (the image pgvector/pgvector)"
    );
    assert_same_answers(&db, &indexed, &main, &mut numbers).await;
    assert_same_answers(&db, &indexed, &other, &mut numbers).await;

    // Replaced, added and deleted while there is one.
    let changed = [
        numbers.document("file4", MODEL, VOLUME),
        numbers.document(&format!("file{DOCUMENTS}"), MODEL, VOLUME),
    ];
    save(&indexed, &main, &changed).await;
    let kept = indexed.documents(WORKSPACE, &main).await.expect("list");
    let deleted = indexed
        .delete_document(WORKSPACE, PERSON, &main, &kept[0].id)
        .await
        .expect("delete");
    assert!(deleted);
    assert_same_answers(&db, &indexed, &main, &mut numbers).await;
}
