//! Keeps the index of passages in `PostgreSQL`: makes its tables, fills in what is missing, and adds the passages of a new document.

use std::fmt::Write;

use loamz_agents_knowledge::{bm25::tokens, vector::from_bytes};
use sqlx::{Any, AnyConnection, Row, Transaction, any::AnyRow};

use crate::{Db, DbError, db::Engine};

const TABLES: &str = include_str!("passage_index.sql");

/// Servers that start at the same time make the tables one after the other: the key of the lock they take.
const SETUP_LOCK: i64 = 0x6c6f_616d_7a69;
/// Passages filled in at a time.
const BATCH: i64 = 200;
/// The index refuses keys of more than about 2,700 bytes, so a longer word (a line of base64) is found by how it begins.
const WORD_CHARS: usize = 200;

/// A passage as the index takes it.
pub(super) struct NewPassage<'a> {
    pub(super) document: &'a str,
    pub(super) position: i64,
    pub(super) collection: &'a str,
    pub(super) model: &'a str,
    pub(super) text: &'a str,
    pub(super) vector: &'a [f32],
}

/// Makes the index ready and says whether this database can have one. Where it cannot, collections are read as a whole instead.
pub(super) async fn prepare(db: &Db) -> Result<bool, DbError> {
    if db.engine == Engine::Sqlite {
        return Ok(false);
    }
    match create_tables(db).await {
        Err(sqlx::Error::Database(reason)) => {
            tracing::warn!(%reason, "no index of passages (it needs pgvector 0.7 or newer): every search reads the whole collection");
            return Ok(false);
        }
        other => other?,
    }

    let filled = fill(db).await?;
    if filled > 0 {
        tracing::info!(
            passages = filled,
            "added passages to the index that were kept before it was there"
        );
    }
    Ok(true)
}

/// Makes the tables unless they are there, and the extension they need.
async fn create_tables(db: &Db) -> Result<(), sqlx::Error> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SELECT CAST(pg_advisory_xact_lock($1) AS TEXT)")
        .bind(SETUP_LOCK)
        .execute(&mut *tx)
        .await?;

    // Only asked for when it is missing: a database's user may often not add extensions, also not one that is there.
    let has_pgvector: bool = sqlx::query_scalar("SELECT to_regtype('halfvec') IS NOT NULL")
        .fetch_one(&mut *tx)
        .await?;
    if !has_pgvector {
        sqlx::query("CREATE EXTENSION IF NOT EXISTS vector SCHEMA public")
            .execute(&mut *tx)
            .await?;
    }
    sqlx::raw_sql(TABLES).execute(&mut *tx).await?;
    tx.commit().await
}

/// Adds the passages that were kept while there was no index, and says how many they were.
async fn fill(db: &Db) -> Result<usize, DbError> {
    let mut filled = 0;
    let mut after = (String::new(), 0);
    loop {
        let mut tx = db.pool().begin().await?;
        let rows = missing(&mut tx, &after).await?;
        for row in &rows {
            after = add_kept(&mut tx, row).await?;
        }
        tx.commit().await?;

        if rows.is_empty() {
            return Ok(filled);
        }
        filled += rows.len();
    }
}

/// The next passages that are not in the index. Their documents cannot be deleted until the transaction is over.
async fn missing(
    tx: &mut Transaction<'_, Any>,
    (document, position): &(String, i64),
) -> Result<Vec<AnyRow>, sqlx::Error> {
    sqlx::query(
        "SELECT p.document_id, p.position, d.collection_id, p.model, p.text, p.embedding \
         FROM chunks p JOIN documents d ON d.id = p.document_id \
         WHERE (p.document_id, p.position) > ($1, $2) \
           AND NOT EXISTS (SELECT 1 FROM passage_vectors v WHERE v.document_id = p.document_id AND v.position = p.position) \
         ORDER BY p.document_id, p.position LIMIT $3 FOR KEY SHARE OF p",
    )
    .bind(document)
    .bind(position)
    .bind(BATCH)
    .fetch_all(&mut **tx)
    .await
}

/// Adds a passage as it is in `chunks`, and says which it was.
async fn add_kept(tx: &mut AnyConnection, row: &AnyRow) -> Result<(String, i64), sqlx::Error> {
    let document: String = row.try_get("document_id")?;
    let position: i64 = row.try_get("position")?;
    let passage = NewPassage {
        document: &document,
        position,
        collection: row.try_get("collection_id")?,
        model: row.try_get("model")?,
        text: row.try_get("text")?,
        vector: &from_bytes(row.try_get("embedding")?),
    };
    add(tx, &passage).await?;
    Ok((document, position))
}

/// Adds a passage. Another server may be filling in the same one, so one that is there already is left as it is.
pub(super) async fn add(
    tx: &mut AnyConnection,
    passage: &NewPassage<'_>,
) -> Result<(), sqlx::Error> {
    let mut words = tokens(passage.text);
    let length = i64::try_from(words.len()).unwrap_or(i64::MAX);
    words.sort_unstable();
    words.dedup();

    sqlx::query(
        "INSERT INTO passage_words (document_id, position, collection_id, length, words) \
         VALUES ($1, $2, $3, $4, string_to_array($5, ' ')) ON CONFLICT DO NOTHING",
    )
    .bind(passage.document)
    .bind(passage.position)
    .bind(passage.collection)
    .bind(length)
    .bind(word_list(&words))
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO passage_vectors (document_id, position, collection_id, model, vector) \
         VALUES ($1, $2, $3, $4, CAST($5 AS halfvec)) ON CONFLICT DO NOTHING",
    )
    .bind(passage.document)
    .bind(passage.position)
    .bind(passage.collection)
    .bind(passage.model)
    .bind(vector_text(passage.vector))
    .execute(tx)
    .await?;
    Ok(())
}

/// Words as the index has them, with spaces between (a word has none).
pub(super) fn word_list(words: &[String]) -> String {
    let indexed: Vec<&str> = words.iter().map(|word| beginning(word)).collect();
    indexed.join(" ")
}

fn beginning(word: &str) -> &str {
    word.char_indices()
        .nth(WORD_CHARS)
        .map_or(word, |(end, _)| &word[..end])
}

/// A vector the way pgvector reads it: `[0.1,-0.2]`.
pub(super) fn vector_text(vector: &[f32]) -> String {
    let mut text = String::with_capacity(vector.len() * 12 + 2);
    for number in vector {
        let before = if text.is_empty() { '[' } else { ',' };
        let _ = write!(text, "{before}{number}");
    }
    text.push(']');
    text
}
