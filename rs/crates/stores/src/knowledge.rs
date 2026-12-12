//! Workspace collections and their derived text index.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use futures_util::TryStreamExt;
use loamz_agents_knowledge::{
    Bm25, Chunk, Hit, IndexError, Nearest, PassageIndex, hybrid,
    vector::{from_bytes, to_bytes},
};
use sha2::{Digest, Sha256};
use sqlx::{Row, any::AnyRow};

use crate::{
    Db, DbError, Saved, audit,
    clock::{new_id, now_ms},
};

#[derive(Clone, Debug)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub created_ms: i64,
}

#[derive(Debug)]
pub struct Document {
    pub id: String,
    pub source: String,
    pub content_hash: String,
    pub volume: String,
    pub file_path: String,
    pub created_ms: i64,
}

pub struct IndexedDocument {
    pub source: String,
    pub content_hash: String,
    pub volume: String,
    pub file_path: String,
    pub model: String,
    pub chunks: Vec<(Chunk, Vec<f32>)>,
}

impl IndexedDocument {
    #[must_use]
    pub fn hash(text: &str) -> String {
        // The tag makes a file indexed before passages had pages be indexed again on the next import.
        format!("{:x}", Sha256::digest(format!("pages\n{text}").as_bytes()))
    }
}

#[derive(Debug)]
pub struct Match {
    pub source: String,
    pub text: String,
    /// The page of the original the passage starts on, when it has pages.
    pub page: Option<u32>,
    pub score: f64,
}

pub struct Search<'a> {
    pub model: &'a str,
    pub question: &'a str,
    pub embedding: &'a [f32],
    pub limit: usize,
    pub files: &'a HashMap<String, HashSet<String>>,
}

#[derive(Clone)]
pub struct Knowledge {
    db: Db,
}

fn collection(row: &AnyRow) -> Result<Collection, DbError> {
    Ok(Collection {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        owner: row.try_get("owner")?,
        created_ms: row.try_get("created_ms")?,
    })
}

fn document(row: &AnyRow) -> Result<Document, DbError> {
    Ok(Document {
        id: row.try_get("id")?,
        source: row.try_get("source")?,
        content_hash: row.try_get("content_hash")?,
        volume: row.try_get("volume")?,
        file_path: row.try_get("file_path")?,
        created_ms: row.try_get("created_ms")?,
    })
}

impl Knowledge {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn list(&self, workspace: &str) -> Result<Vec<Collection>, DbError> {
        sqlx::query("SELECT id, name, owner, created_ms FROM collections WHERE workspace = $1 ORDER BY name")
            .bind(workspace)
            .fetch_all(self.db.pool())
            .await?
            .iter()
            .map(collection)
            .collect()
    }

    pub async fn get(&self, workspace: &str, id: &str) -> Result<Option<Collection>, DbError> {
        sqlx::query(
            "SELECT id, name, owner, created_ms FROM collections WHERE workspace = $1 AND id = $2",
        )
        .bind(workspace)
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?
        .as_ref()
        .map(collection)
        .transpose()
    }

    pub async fn create(
        &self,
        workspace: &str,
        owner: &str,
        name: &str,
    ) -> Result<Saved<Collection>, DbError> {
        let id = new_id();
        let created_ms = now_ms();
        let mut tx = self.db.change(workspace).await?;
        let inserted = sqlx::query("INSERT INTO collections (id, workspace, owner, name, created_ms) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (workspace, name) DO NOTHING")
            .bind(&id)
            .bind(workspace)
            .bind(owner)
            .bind(name)
            .bind(created_ms)
            .execute(&mut *tx)
            .await?;
        if inserted.rows_affected() == 0 {
            return Ok(Saved::NameTaken);
        }
        audit::record(&mut tx, created_ms, owner, "collection.create", &id, "").await?;
        tx.commit().await?;
        Ok(Saved::Done(Collection {
            id,
            name: name.into(),
            owner: owner.into(),
            created_ms,
        }))
    }

    pub async fn delete(&self, workspace: &str, actor: &str, id: &str) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let deleted =
            sqlx::query("DELETE FROM collections WHERE workspace = $1 AND owner = $2 AND id = $3")
                .bind(workspace)
                .bind(actor)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        if deleted.rows_affected() == 0 {
            return Ok(false);
        }
        audit::record(&mut tx, now_ms(), actor, "collection.delete", id, "").await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn documents(&self, workspace: &str, id: &str) -> Result<Vec<Document>, DbError> {
        sqlx::query("SELECT d.id, d.source, d.content_hash, d.volume, d.file_path, d.created_ms FROM documents d JOIN collections c ON c.id = d.collection_id WHERE c.workspace = $1 AND c.id = $2 ORDER BY d.source")
            .bind(workspace).bind(id).fetch_all(self.db.pool()).await?.iter().map(document).collect()
    }

    /// The hash of the text indexed for a file with `model`, if it was.
    pub async fn indexed_hash(
        &self,
        collection: &str,
        volume: &str,
        source: &str,
        model: &str,
    ) -> Result<Option<String>, DbError> {
        Ok(sqlx::query_scalar("SELECT d.content_hash FROM documents d WHERE d.collection_id = $1 AND d.volume = $2 AND d.source = $3 AND EXISTS (SELECT 1 FROM chunks p WHERE p.document_id = d.id AND p.model = $4)")
            .bind(collection)
            .bind(volume)
            .bind(source)
            .bind(model)
            .fetch_optional(self.db.pool())
            .await?)
    }

    pub async fn replace_documents(
        &self,
        workspace: &str,
        actor: &str,
        id: &str,
        docs: &[IndexedDocument],
    ) -> Result<Option<Vec<Document>>, DbError> {
        let mut tx = self.db.change(workspace).await?;
        // Lock the collection before replacing documents so concurrent writes to a source serialize.
        let owned = sqlx::query(
            "UPDATE collections SET name = name WHERE workspace = $1 AND owner = $2 AND id = $3",
        )
        .bind(workspace)
        .bind(actor)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if owned.rows_affected() == 0 {
            return Ok(None);
        }
        let mut saved = Vec::with_capacity(docs.len());
        for doc in docs {
            let doc_id = new_id();
            let now = now_ms();
            sqlx::query(
                "DELETE FROM documents WHERE collection_id = $1 AND source = $2 AND volume = $3",
            )
            .bind(id)
            .bind(&doc.source)
            .bind(&doc.volume)
            .execute(&mut *tx)
            .await?;
            sqlx::query("INSERT INTO documents (id, collection_id, source, content_hash, volume, file_path, created_ms) VALUES ($1, $2, $3, $4, $5, $6, $7)")
                .bind(&doc_id).bind(id).bind(&doc.source).bind(&doc.content_hash).bind(&doc.volume).bind(&doc.file_path).bind(now)
                .execute(&mut *tx).await?;
            for (chunk, embedding) in &doc.chunks {
                sqlx::query("INSERT INTO chunks (document_id, position, text, embedding, model, page) VALUES ($1, $2, $3, $4, $5, $6)")
                    .bind(&doc_id)
                    .bind(i64::try_from(chunk.position).map_err(|error| sqlx::Error::Encode(Box::new(error)))?)
                    .bind(&chunk.text).bind(to_bytes(embedding)).bind(&doc.model).bind(i64::from(chunk.page.unwrap_or(0)))
                    .execute(&mut *tx).await?;
            }
            audit::record(&mut tx, now, actor, "document.replace", &doc_id, id).await?;
            saved.push(Document {
                id: doc_id,
                source: doc.source.clone(),
                content_hash: doc.content_hash.clone(),
                volume: doc.volume.clone(),
                file_path: doc.file_path.clone(),
                created_ms: now,
            });
        }
        tx.commit().await?;
        Ok(Some(saved))
    }

    pub async fn delete_document(
        &self,
        workspace: &str,
        actor: &str,
        id: &str,
        doc: &str,
    ) -> Result<bool, DbError> {
        let mut tx = self.db.change(workspace).await?;
        let deleted = sqlx::query("DELETE FROM documents WHERE id = $1 AND collection_id IN (SELECT id FROM collections WHERE workspace = $2 AND owner = $3 AND id = $4)")
            .bind(doc).bind(workspace).bind(actor).bind(id).execute(&mut *tx).await?;
        if deleted.rows_affected() == 0 {
            return Ok(false);
        }
        audit::record(&mut tx, now_ms(), actor, "document.delete", doc, id).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// The best passages of a collection for a question, by words and by meaning together.
    pub async fn search(
        &self,
        workspace: &str,
        id: &str,
        query: Search<'_>,
    ) -> Result<Vec<Match>, DbError> {
        let index = Stored {
            db: &self.db,
            workspace,
            model: query.model,
            files: query.files,
        };
        let hits = hybrid(&index, id, query.question, query.embedding, query.limit)
            .await
            .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
        let mut found = Vec::with_capacity(hits.len());
        for hit in hits {
            let Some((document, position)) = hit.chunk.split_once(':') else {
                continue;
            };
            let position: i64 = position
                .parse()
                .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
            let row = sqlx::query("SELECT d.source, p.text, p.page FROM chunks p JOIN documents d ON d.id = p.document_id WHERE p.document_id = $1 AND p.position = $2")
                .bind(document)
                .bind(position)
                .fetch_optional(self.db.pool())
                .await?;
            // A document deleted while it was being searched is no longer there to give.
            if let Some(row) = row {
                found.push(Match {
                    source: row.try_get("source")?,
                    text: row.try_get("text")?,
                    page: u32::try_from(row.try_get::<i64, _>("page")?)
                        .ok()
                        .filter(|page| *page > 0),
                    score: hit.score,
                });
            }
        }
        Ok(found)
    }
}

const PASSAGES: &str = "FROM chunks p JOIN documents d ON d.id = p.document_id JOIN collections c ON c.id = d.collection_id WHERE c.workspace = $1 AND c.id = $2 ORDER BY d.id, p.position";

/// The `PassageIndex` over the database: rows are read as a stream and scored as they come, each pass reading only the column it
/// ranks by, so a large collection is never held in memory. A passage's id is `document:position`.
struct Stored<'a> {
    db: &'a Db,
    workspace: &'a str,
    model: &'a str,
    files: &'a HashMap<String, HashSet<String>>,
}

impl Stored<'_> {
    /// The id of a row's passage, or nothing when it came from a file the person can no longer see.
    fn passage(&self, row: &AnyRow) -> Result<Option<String>, sqlx::Error> {
        let volume: String = row.try_get("volume")?;
        if !volume.is_empty() {
            let path: String = row.try_get("file_path")?;
            if !self
                .files
                .get(&volume)
                .is_some_and(|paths| paths.contains(&path))
            {
                return Ok(None);
            }
        }
        Ok(Some(format!(
            "{}:{}",
            row.try_get::<String, _>("id")?,
            row.try_get::<i64, _>("position")?
        )))
    }
}

fn failed(error: &sqlx::Error) -> IndexError {
    IndexError(error.to_string())
}

fn hits(found: Vec<(String, f64)>) -> Vec<Hit> {
    found
        .into_iter()
        .map(|(chunk, score)| Hit { chunk, score })
        .collect()
}

#[async_trait]
impl PassageIndex for Stored<'_> {
    async fn by_words(
        &self,
        collection: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError> {
        let sql = format!("SELECT d.id, d.volume, d.file_path, p.position, p.text {PASSAGES}");
        let mut rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(self.workspace)
            .bind(collection)
            .fetch(self.db.pool());
        let mut scorer = Bm25::new(question);
        while let Some(row) = rows.try_next().await.map_err(|e| failed(&e))? {
            if let Some(id) = self.passage(&row).map_err(|e| failed(&e))? {
                let text: String = row.try_get("text").map_err(|e| failed(&e))?;
                scorer.add(id, &text);
            }
        }
        Ok(hits(scorer.best(limit)))
    }

    async fn by_meaning(
        &self,
        collection: &str,
        question: &[f32],
        limit: usize,
    ) -> Result<Vec<Hit>, IndexError> {
        let sql = format!(
            "SELECT d.id, d.volume, d.file_path, p.position, p.embedding, p.model {PASSAGES}"
        );
        let mut rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(self.workspace)
            .bind(collection)
            .fetch(self.db.pool());
        let mut nearest = Nearest::new(question, limit);
        let mut order = 0;
        while let Some(row) = rows.try_next().await.map_err(|e| failed(&e))? {
            // A vector of another embedding model is not comparable.
            if row.try_get::<String, _>("model").map_err(|e| failed(&e))? != self.model {
                continue;
            }
            if let Some(id) = self.passage(&row).map_err(|e| failed(&e))? {
                let bytes: Vec<u8> = row.try_get("embedding").map_err(|e| failed(&e))?;
                nearest.add(order, id, &from_bytes(&bytes));
                order += 1;
            }
        }
        Ok(hits(nearest.best()))
    }
}
