//! How long a search of a large collection takes, with the index of passages and by reading the whole collection, on a throw-away
//! `PostgreSQL` with pgvector.
//!
//! ```text
//! cargo run --release -p loamz-agents-stores --example search -- postgres://…/database [passages]
//! ```
#![allow(
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::{collections::HashMap, time::Duration};

use loamz_agents_knowledge::{Chunk, normalize};
use loamz_agents_stores::{Db, IndexedDocument, Knowledge, Saved, Search};
use tokio::time::Instant;

type Failure = Box<dyn std::error::Error + Send + Sync>;

const MODEL: &str = "pretended";
const PASSAGES: usize = 54_000;
const PER_DOCUMENT: usize = 50;
const WORDS_PER_PASSAGE: usize = 180;
const VOCABULARY: f64 = 50_000.0;
const DIMENSIONS: usize = 1536;
const SEARCHES: usize = 20;

/// The same numbers on every run.
struct Numbers(u64);

impl Numbers {
    /// From 0 to 1.
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as f64 / f64::from(1u32 << 31)
    }

    /// Words as often as in a language: the second most common half as often as the first, and so on.
    fn text(&mut self, words: usize) -> String {
        let word = |_| format!("w{}", VOCABULARY.powf(self.next()) as usize);
        (0..words).map(word).collect::<Vec<_>>().join(" ")
    }

    fn vector(&mut self) -> Vec<f32> {
        normalize((0..DIMENSIONS).map(|_| self.next() as f32 - 0.5).collect())
    }

    fn document(&mut self, name: usize) -> IndexedDocument {
        let passage = |position| {
            let text = self.text(WORDS_PER_PASSAGE);
            let chunk = Chunk {
                position,
                text,
                page: None,
            };
            (chunk, self.vector())
        };
        IndexedDocument {
            source: name.to_string(),
            content_hash: String::new(),
            volume: String::new(),
            file_path: String::new(),
            model: MODEL.into(),
            chunks: (0..PER_DOCUMENT).map(passage).collect(),
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Failure> {
    let mut arguments = std::env::args().skip(1);
    let url = arguments.next().ok_or("give the address of a database")?;
    let passages = arguments.next().map_or(Ok(PASSAGES), |n| n.parse())?;

    let db = Db::connect_scratch(&url).await?;
    let scan = Knowledge::without_index(db.clone());
    let Saved::Done(collection) = scan.create("w", "ada", "large").await? else {
        return Err("the collection is there already".into());
    };
    let mut numbers = Numbers(7);
    for name in 0..passages.div_ceil(PER_DOCUMENT) {
        let document = numbers.document(name);
        scan.replace_documents("w", "ada", &collection.id, &[document])
            .await?;
    }

    let start = Instant::now();
    let indexed = Knowledge::open(db.clone()).await?;
    if !indexed.is_indexed() {
        return Err("this database has no pgvector".into());
    }
    println!(
        "{passages} passages put in the index in {:.1?}",
        start.elapsed()
    );
    // What PostgreSQL does by itself a minute after a large change.
    for table in ["chunks", "passage_words", "passage_vectors"] {
        let sql = sqlx::AssertSqlSafe(format!("VACUUM ANALYZE {table}"));
        sqlx::query(sql).execute(db.pool()).await?;
    }

    measure("reading the collection", &scan, &collection.id).await?;
    measure("with the index", &indexed, &collection.id).await?;
    Ok(())
}

async fn measure(name: &str, knowledge: &Knowledge, collection: &str) -> Result<(), Failure> {
    let mut numbers = Numbers(11);
    let mut times: Vec<Duration> = Vec::with_capacity(SEARCHES);
    for _ in 0..SEARCHES {
        let question = numbers.text(10);
        let embedding = numbers.vector();
        let query = Search {
            model: MODEL,
            question: &question,
            embedding: &embedding,
            limit: 8,
            files: &HashMap::new(),
        };
        let start = Instant::now();
        knowledge.search("w", collection, query).await?;
        times.push(start.elapsed());
    }
    times.sort_unstable();
    println!(
        "{name}: half of the searches under {} ms, all under {} ms",
        times[SEARCHES / 2].as_millis(),
        times[SEARCHES - 1].as_millis()
    );
    Ok(())
}
