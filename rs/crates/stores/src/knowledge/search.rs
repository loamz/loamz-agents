//! Searching a collection: the engine finds passages by words and by meaning, the two answers become one, and each passage is read for
//! whoever asks.

use std::collections::{HashMap, HashSet};

use loamz_agents_knowledge::{Hit, IndexError, PassageIndex, hybrid};
use sqlx::Row;

use super::{Knowledge, indexed::Indexed, scan::Scan};
use crate::{Db, DbError};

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
    /// The files the person may read, by volume. A document that came from another file is not searched.
    pub files: &'a HashMap<String, HashSet<String>>,
}

/// Which passage: the document and the place in it.
pub(super) type PassageId = (String, i64);

/// What both engines need to know of a search.
#[derive(Clone, Copy)]
pub(super) struct Scope<'a> {
    pub(super) db: &'a Db,
    pub(super) workspace: &'a str,
    /// Only vectors of the same embedding model can be compared.
    pub(super) model: &'a str,
    files: &'a HashMap<String, HashSet<String>>,
}

impl Scope<'_> {
    /// Whether the person may read a document that came from this file. One that came from no file is the collection's own.
    pub(super) fn may_read(&self, volume: &str, path: &str) -> bool {
        volume.is_empty()
            || self
                .files
                .get(volume)
                .is_some_and(|paths| paths.contains(path))
    }
}

impl Knowledge {
    /// The best passages of a collection for a question, by words and by meaning together.
    pub async fn search(
        &self,
        workspace: &str,
        collection: &str,
        query: Search<'_>,
    ) -> Result<Vec<Match>, DbError> {
        let scope = Scope {
            db: &self.db,
            workspace,
            model: query.model,
            files: query.files,
        };
        let engine: &dyn PassageIndex = if self.indexed {
            &Indexed(scope)
        } else {
            &Scan(scope)
        };

        let hits = hybrid(
            engine,
            collection,
            query.question,
            query.embedding,
            query.limit,
        )
        .await
        .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;

        let mut matches = Vec::with_capacity(hits.len());
        for hit in &hits {
            matches.extend(read(&scope, hit).await?);
        }
        Ok(matches)
    }
}

/// The text of a passage that was found. A document that was deleted during the search is no longer there to give, and one that came in
/// during the search may be from a file the person cannot read, so that is checked here once more.
async fn read(scope: &Scope<'_>, hit: &Hit) -> Result<Option<Match>, sqlx::Error> {
    let Some((document, position)) = passage_id(&hit.chunk) else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT d.source, d.volume, d.file_path, p.text, p.page \
         FROM chunks p JOIN documents d ON d.id = p.document_id WHERE p.document_id = $1 AND p.position = $2",
    )
    .bind(document)
    .bind(position)
    .fetch_optional(scope.db.pool())
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };
    if !scope.may_read(row.try_get("volume")?, row.try_get("file_path")?) {
        return Ok(None);
    }
    Ok(Some(Match {
        source: row.try_get("source")?,
        text: row.try_get("text")?,
        page: u32::try_from(row.try_get::<i64, _>("page")?)
            .ok()
            .filter(|page| *page > 0),
        score: hit.score,
    }))
}

/// The passages an engine found, named `document:position`.
pub(super) fn hits(found: Vec<(PassageId, f64)>) -> Vec<Hit> {
    found
        .into_iter()
        .map(|((document, position), score)| Hit {
            chunk: format!("{document}:{position}"),
            score,
        })
        .collect()
}

fn passage_id(chunk: &str) -> Option<(&str, i64)> {
    let (document, position) = chunk.split_once(':')?;
    Some((document, position.parse().ok()?))
}

pub(super) fn failed(error: &sqlx::Error) -> IndexError {
    IndexError(error.to_string())
}
