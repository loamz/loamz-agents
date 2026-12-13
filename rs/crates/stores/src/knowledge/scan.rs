//! Finds passages by reading the whole collection, on any database. The rows are read as a stream and scored as they come, and each
//! question reads only the column it ranks by, so a large collection is never held in memory.

use async_trait::async_trait;
use futures_util::TryStreamExt;
use loamz_agents_knowledge::{Bm25, Hit, IndexError, Nearest, PassageIndex, vector::from_bytes};
use sqlx::{Row, any::AnyRow};

use super::search::{PassageId, Scope, failed, hits};

const TEXTS: &str = "SELECT d.id, d.volume, d.file_path, p.position, p.text \
    FROM chunks p JOIN documents d ON d.id = p.document_id JOIN collections c ON c.id = d.collection_id \
    WHERE c.workspace = $1 AND c.id = $2";

const VECTORS: &str = "SELECT d.id, d.volume, d.file_path, p.position, p.embedding \
    FROM chunks p JOIN documents d ON d.id = p.document_id JOIN collections c ON c.id = d.collection_id \
    WHERE c.workspace = $1 AND c.id = $2 AND p.model = $3 ORDER BY d.id, p.position";

pub(super) struct Scan<'a>(pub(super) Scope<'a>);

impl Scan<'_> {
    /// Which passage a row is, or nothing when it came from a file the person cannot read.
    fn readable_passage(&self, row: &AnyRow) -> Result<Option<PassageId>, sqlx::Error> {
        if !self
            .0
            .may_read(row.try_get("volume")?, row.try_get("file_path")?)
        {
            return Ok(None);
        }
        Ok(Some((row.try_get("id")?, row.try_get("position")?)))
    }

    async fn best_by_words(
        &self,
        collection: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Hit>, sqlx::Error> {
        let mut rows = sqlx::query(TEXTS)
            .bind(self.0.workspace)
            .bind(collection)
            .fetch(self.0.db.pool());

        let mut scorer = Bm25::new(question);
        while let Some(row) = rows.try_next().await? {
            if let Some(passage) = self.readable_passage(&row)? {
                scorer.add(passage, row.try_get("text")?);
            }
        }
        Ok(hits(scorer.best(limit)))
    }

    async fn best_by_meaning(
        &self,
        collection: &str,
        question: &[f32],
        limit: usize,
    ) -> Result<Vec<Hit>, sqlx::Error> {
        let mut rows = sqlx::query(VECTORS)
            .bind(self.0.workspace)
            .bind(collection)
            .bind(self.0.model)
            .fetch(self.0.db.pool());

        let mut nearest = Nearest::new(question, limit);
        let mut order = 0;
        while let Some(row) = rows.try_next().await? {
            if let Some(passage) = self.readable_passage(&row)? {
                nearest.add(order, passage, &from_bytes(row.try_get("embedding")?));
                order += 1;
            }
        }
        Ok(hits(nearest.best()))
    }
}

#[async_trait]
impl PassageIndex for Scan<'_> {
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
