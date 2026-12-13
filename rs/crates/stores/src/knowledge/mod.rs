//! Workspace collections, their documents, and the passages the documents were cut into.

mod indexed;
mod passage_index;
mod scan;
mod search;

use loamz_agents_knowledge::{Chunk, vector::to_bytes};
use sha2::{Digest, Sha256};
use sqlx::{AnyConnection, Row, any::AnyRow};

use self::passage_index::NewPassage;
pub use self::search::{Match, Search};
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

#[derive(Clone)]
pub struct Knowledge {
    db: Db,
    /// Whether the database has an index of passages, which then has to know every passage.
    indexed: bool,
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
    /// Searches with an index where the database can have one (`PostgreSQL` with pgvector), and makes it ready first.
    pub async fn open(db: Db) -> Result<Self, DbError> {
        let indexed = passage_index::prepare(&db).await?;
        Ok(Self { db, indexed })
    }

    /// Searches by reading the whole collection, on any database.
    #[must_use]
    pub fn without_index(db: Db) -> Self {
        Self { db, indexed: false }
    }

    #[must_use]
    pub fn is_indexed(&self) -> bool {
        self.indexed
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
            self.add_passages(&mut tx, id, &doc_id, doc).await?;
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

    async fn add_passages(
        &self,
        tx: &mut AnyConnection,
        collection: &str,
        document: &str,
        doc: &IndexedDocument,
    ) -> Result<(), DbError> {
        for (chunk, embedding) in &doc.chunks {
            let position = i64::try_from(chunk.position)
                .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
            sqlx::query("INSERT INTO chunks (document_id, position, text, embedding, model, page) VALUES ($1, $2, $3, $4, $5, $6)")
                .bind(document)
                .bind(position)
                .bind(&chunk.text)
                .bind(to_bytes(embedding))
                .bind(&doc.model)
                .bind(i64::from(chunk.page.unwrap_or(0)))
                .execute(&mut *tx)
                .await?;

            if self.indexed {
                let passage = NewPassage {
                    document,
                    position,
                    collection,
                    model: &doc.model,
                    text: &chunk.text,
                    vector: embedding,
                };
                passage_index::add(tx, &passage).await?;
            }
        }
        Ok(())
    }
}
