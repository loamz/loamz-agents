//! Finds passages with the index in `PostgreSQL` (see `passage_index.sql`), so only the passages that may be among the best leave the
//! database. It ranks like `Scan`: by words with the same scorer, by meaning by comparing every vector.

use async_trait::async_trait;
use futures_util::TryStreamExt;
use loamz_agents_knowledge::{
    Bm25, Hit, IndexError, PassageIndex, Statistics, bm25::words as words_of,
};
use sqlx::Row;

use super::{
    passage_index::{vector_text, word_list},
    search::{PassageId, Scope, failed, hits},
};

/// Leaves out documents the person cannot read. `$2` names the ones they can, or is empty when that is all of them.
macro_rules! readable {
    () => {
        "($2 = '' OR p.document_id IN (SELECT unnest(string_to_array($2, ','))))"
    };
}

const TOTALS: &str = concat!(
    "SELECT COUNT(*) AS passages, COALESCE(SUM(p.length), 0) AS total_length \
     FROM passage_words p WHERE p.collection_id = $1 AND ",
    readable!()
);

const DOCUMENT_FREQUENCY: &str = concat!(
    "SELECT (SELECT COUNT(*) FROM passage_words p \
             WHERE p.collection_id = $1 AND p.words @> ARRAY[asked.word] AND ",
    readable!(),
    ") FROM unnest(string_to_array($3, ' ')) WITH ORDINALITY AS asked (word, place) ORDER BY asked.place"
);

// The words are in a query of their own so that PostgreSQL plans without seeing them. Seeing that they are in many passages, it would leave
// the index and read the words of every passage, which takes ten times longer.
const WITH_ONE_OF_THE_WORDS: &str = concat!(
    "SELECT p.document_id, p.position, c.text \
     FROM passage_words p JOIN chunks c ON c.document_id = p.document_id AND c.position = p.position \
     WHERE p.collection_id = $1 AND p.words && (SELECT string_to_array($3, ' ')) AND ",
    readable!()
);

// The question is read once, in a query of its own: written in place, PostgreSQL may parse it again for every passage.
const NEAREST: &str = concat!(
    "SELECT p.document_id, p.position, p.vector <#> (SELECT CAST($3 AS halfvec)) AS distance \
     FROM passage_vectors p \
     WHERE p.collection_id = $1 AND p.model = $4 AND vector_dims(p.vector) = $5 AND ",
    readable!(),
    " ORDER BY distance, p.document_id, p.position LIMIT $6"
);

pub(super) struct Indexed<'a>(pub(super) Scope<'a>);

impl Indexed<'_> {
    async fn best_by_words(
        &self,
        collection: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Hit>, sqlx::Error> {
        let words = words_of(question);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let Some(readable) = self.readable_documents(collection).await? else {
            return Ok(Vec::new());
        };

        let statistics = self.statistics(collection, &readable, &words).await?;
        let looked_for: Vec<String> = words
            .iter()
            .zip(statistics.telling())
            .filter(|(_, telling)| *telling)
            .map(|(word, _)| word.clone())
            .collect();

        let mut rows = sqlx::query(WITH_ONE_OF_THE_WORDS)
            .bind(collection)
            .bind(&readable)
            .bind(word_list(&looked_for))
            .fetch(self.0.db.pool());
        let mut scorer = Bm25::counted(words, statistics);
        while let Some(row) = rows.try_next().await? {
            let passage: PassageId = (row.try_get("document_id")?, row.try_get("position")?);
            scorer.add_counted(passage, row.try_get("text")?);
        }
        Ok(hits(scorer.best(limit)))
    }

    async fn best_by_meaning(
        &self,
        collection: &str,
        question: &[f32],
        limit: usize,
    ) -> Result<Vec<Hit>, sqlx::Error> {
        if question.is_empty() {
            return Ok(Vec::new());
        }
        let Some(readable) = self.readable_documents(collection).await? else {
            return Ok(Vec::new());
        };

        let rows = sqlx::query(NEAREST)
            .bind(collection)
            .bind(&readable)
            .bind(vector_text(question))
            .bind(self.0.model)
            .bind(database_number(question.len()))
            .bind(database_number(limit))
            .fetch_all(self.0.db.pool())
            .await?;

        let mut found: Vec<(PassageId, f64)> = Vec::with_capacity(rows.len());
        for row in &rows {
            // The database gives the negative of the cosine, so that the nearest comes first.
            let likeness = -row.try_get::<f64, _>("distance")?;
            if likeness > 0.0 {
                let passage = (row.try_get("document_id")?, row.try_get("position")?);
                found.push((passage, likeness));
            }
        }
        Ok(hits(found))
    }

    /// The documents of the collection the person may read: their ids with commas between, empty when it is every document, and nothing
    /// when there is none.
    async fn readable_documents(&self, collection: &str) -> Result<Option<String>, sqlx::Error> {
        let documents = sqlx::query(
            "SELECT d.id, d.volume, d.file_path FROM documents d JOIN collections c ON c.id = d.collection_id \
             WHERE c.workspace = $1 AND c.id = $2",
        )
        .bind(self.0.workspace)
        .bind(collection)
        .fetch_all(self.0.db.pool())
        .await?;

        let mut readable: Vec<&str> = Vec::with_capacity(documents.len());
        for document in &documents {
            if self
                .0
                .may_read(document.try_get("volume")?, document.try_get("file_path")?)
            {
                readable.push(document.try_get("id")?);
            }
        }
        Ok(match readable.len() {
            0 => None,
            all if all == documents.len() => Some(String::new()),
            _ => Some(readable.join(",")),
        })
    }

    async fn statistics(
        &self,
        collection: &str,
        readable: &str,
        words: &[String],
    ) -> Result<Statistics, sqlx::Error> {
        let totals = sqlx::query(TOTALS)
            .bind(collection)
            .bind(readable)
            .fetch_one(self.0.db.pool())
            .await?;
        let document_frequency: Vec<i64> = sqlx::query_scalar(DOCUMENT_FREQUENCY)
            .bind(collection)
            .bind(readable)
            .bind(word_list(words))
            .fetch_all(self.0.db.pool())
            .await?;

        Ok(Statistics {
            passages: count(totals.try_get("passages")?),
            total_length: count(totals.try_get("total_length")?),
            document_frequency: document_frequency.into_iter().map(count).collect(),
        })
    }
}

fn count(number: i64) -> usize {
    usize::try_from(number).unwrap_or(0)
}

fn database_number(number: usize) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

#[async_trait]
impl PassageIndex for Indexed<'_> {
    async fn by_words(
        &self,
        collection: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError> {
        self.best_by_words(collection, question, limit)
            .await
            .map_err(|error| failed(&error))
    }

    async fn by_meaning(
        &self,
        collection: &str,
        question: &[f32],
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError> {
        self.best_by_meaning(collection, question, limit)
            .await
            .map_err(|error| failed(&error))
    }
}
