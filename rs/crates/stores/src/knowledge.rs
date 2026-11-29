//! Workspace collections and their derived text index.

use std::collections::{HashMap, HashSet};

use loamz_agents_knowledge::{
    Chunk, InMemory, Passage, PassageIndex, hybrid,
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
        format!("{:x}", Sha256::digest(text.as_bytes()))
    }
}

#[derive(Debug)]
pub struct Match {
    pub source: String,
    pub text: String,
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
        let mut tx = self.db.pool().begin().await?;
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
        audit::record(
            &mut tx,
            workspace,
            created_ms,
            owner,
            "collection.create",
            &id,
            "",
        )
        .await?;
        tx.commit().await?;
        Ok(Saved::Done(Collection {
            id,
            name: name.into(),
            owner: owner.into(),
            created_ms,
        }))
    }

    pub async fn delete(&self, workspace: &str, actor: &str, id: &str) -> Result<bool, DbError> {
        let mut tx = self.db.pool().begin().await?;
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
        audit::record(
            &mut tx,
            workspace,
            now_ms(),
            actor,
            "collection.delete",
            id,
            "",
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn documents(&self, workspace: &str, id: &str) -> Result<Vec<Document>, DbError> {
        sqlx::query("SELECT d.id, d.source, d.content_hash, d.volume, d.file_path, d.created_ms FROM documents d JOIN collections c ON c.id = d.collection_id WHERE c.workspace = $1 AND c.id = $2 ORDER BY d.source")
            .bind(workspace).bind(id).fetch_all(self.db.pool()).await?.iter().map(document).collect()
    }

    pub async fn replace_documents(
        &self,
        workspace: &str,
        actor: &str,
        id: &str,
        docs: &[IndexedDocument],
    ) -> Result<Option<Vec<Document>>, DbError> {
        let mut tx = self.db.pool().begin().await?;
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
                sqlx::query("INSERT INTO chunks (document_id, position, text, embedding, model) VALUES ($1, $2, $3, $4, $5)")
                    .bind(&doc_id)
                    .bind(i64::try_from(chunk.position).map_err(|error| sqlx::Error::Encode(Box::new(error)))?)
                    .bind(&chunk.text).bind(to_bytes(embedding)).bind(&doc.model)
                    .execute(&mut *tx).await?;
            }
            audit::record(
                &mut tx,
                workspace,
                now,
                actor,
                "document.replace",
                &doc_id,
                id,
            )
            .await?;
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
        let mut tx = self.db.pool().begin().await?;
        let deleted = sqlx::query("DELETE FROM documents WHERE id = $1 AND collection_id IN (SELECT id FROM collections WHERE workspace = $2 AND owner = $3 AND id = $4)")
            .bind(doc).bind(workspace).bind(actor).bind(id).execute(&mut *tx).await?;
        if deleted.rows_affected() == 0 {
            return Ok(false);
        }
        audit::record(
            &mut tx,
            workspace,
            now_ms(),
            actor,
            "document.delete",
            doc,
            id,
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn search(
        &self,
        workspace: &str,
        id: &str,
        query: Search<'_>,
    ) -> Result<Vec<Match>, DbError> {
        let rows = sqlx::query("SELECT d.id, d.source, d.volume, d.file_path, p.position, p.text, p.embedding, p.model FROM chunks p JOIN documents d ON d.id = p.document_id JOIN collections c ON c.id = d.collection_id WHERE c.workspace = $1 AND c.id = $2 ORDER BY d.id, p.position")
            .bind(workspace).bind(id).fetch_all(self.db.pool()).await?;
        let mut passages = Vec::with_capacity(rows.len());
        let mut sources = HashMap::with_capacity(rows.len());
        for row in rows {
            let volume: String = row.try_get("volume")?;
            if !volume.is_empty()
                && !query.files.get(&volume).is_some_and(|paths| {
                    row.try_get::<String, _>("file_path")
                        .is_ok_and(|path| paths.contains(&path))
                })
            {
                continue;
            }
            let key = format!(
                "{}:{}",
                row.try_get::<String, _>("id")?,
                row.try_get::<i64, _>("position")?
            );
            let text: String = row.try_get("text")?;
            let source: String = row.try_get("source")?;
            let embedding = if row.try_get::<String, _>("model")? == query.model {
                from_bytes(&row.try_get::<Vec<u8>, _>("embedding")?)
            } else {
                vec![]
            };
            sources.insert(key.clone(), (source, text.clone()));
            passages.push(Passage {
                id: key,
                text,
                embedding,
            });
        }
        let index: Box<dyn PassageIndex> = Box::new(InMemory::new([(id.to_owned(), passages)]));
        let hits = hybrid(
            index.as_ref(),
            id,
            query.question,
            query.embedding,
            query.limit,
        )
        .await
        .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
        Ok(hits
            .into_iter()
            .filter_map(|hit| {
                let (source, text) = sources.remove(&hit.chunk)?;
                Some(Match {
                    source,
                    text,
                    score: hit.score,
                })
            })
            .collect())
    }
}
