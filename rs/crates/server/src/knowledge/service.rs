//! What knowledge does: chunking, embedding and searching, and what a person may still see of an import. Knows nothing of HTTP.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use loamz_agents_knowledge::{Chunker, DocumentReader, Embedder, normalize};
use loamz_agents_stores::{Document, Imports, IndexedDocument, Knowledge, Match, Search};
use tokio::sync::Semaphore;

use crate::{
    error::{Error, Result},
    files::{Access, Files},
    member::Member,
};

pub(crate) const MAX_TEXT: usize = 128 * 1024;

pub(crate) const MAX_FILES: usize = 2000;

/// How many files left out, and how many read in part, an import names; the counts are of all of them.
pub(crate) const MAX_NAMED: usize = 200;

/// Passages one document may become.
pub(crate) const MAX_PASSAGES: usize = 1000;

pub(crate) const MAX_EMBED_BATCH: usize = 32;

#[derive(Clone)]
pub struct KnowledgeApi {
    pub store: Knowledge,
    pub embedder: Arc<dyn Embedder>,
    /// Turns the files of an import into text.
    pub reader: Arc<dyn DocumentReader>,
    pub imports: Imports,
    /// How many imports are read at once on this server; the others wait their turn.
    pub importing: Arc<Semaphore>,
}

pub(crate) fn label(value: &str, max: usize) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(Error::Invalid("invalid name or source".into()));
    }
    Ok(value)
}

pub(crate) fn available() -> Error {
    Error::Unavailable("embeddings are not available".into())
}

pub(crate) async fn embed(embedder: &dyn Embedder, texts: &[String]) -> Result<Vec<Vec<f32>>> {
    let vectors = tokio::time::timeout(Duration::from_secs(20), embedder.embed(texts))
        .await
        .map_err(|_| available())?
        .map_err(|_| available())?;
    if vectors.len() != texts.len()
        || vectors
            .iter()
            .any(|v| v.is_empty() || v.len() > 4096 || v.iter().any(|n| !n.is_finite()))
    {
        return Err(available());
    }
    Ok(vectors.into_iter().map(normalize).collect())
}

pub(crate) async fn index(
    embedder: &dyn Embedder,
    source: &str,
    text: &str,
    volume: &str,
    file_path: &str,
) -> Result<IndexedDocument> {
    let chunks = Chunker::default().chunks(text);
    if chunks.is_empty() || chunks.len() > MAX_PASSAGES {
        return Err(Error::Invalid(format!(
            "document must contain text and fit in {MAX_PASSAGES} passages"
        )));
    }
    let mut vectors = Vec::new();
    for batch in chunks.chunks(MAX_EMBED_BATCH) {
        let texts: Vec<_> = batch.iter().map(|c| c.text.clone()).collect();
        vectors.extend(embed(embedder, &texts).await?);
    }
    Ok(IndexedDocument {
        source: source.into(),
        content_hash: IndexedDocument::hash(text),
        volume: volume.into(),
        file_path: file_path.into(),
        model: embedder.model().into(),
        chunks: chunks.into_iter().zip(vectors).collect(),
    })
}

pub(crate) async fn collection(
    api: &KnowledgeApi,
    m: &Member,
    id: &str,
    write: bool,
) -> Result<()> {
    api.store
        .get(&m.ws, id)
        .await?
        .filter(|c| !write || (m.standing.may_build() && c.owner == m.caller.subject))
        .ok_or(Error::NotFound)?;
    Ok(())
}

pub(crate) async fn allowed_files(
    files: &dyn Files,
    access: &Access<'_>,
    docs: &[Document],
) -> Result<HashMap<String, HashSet<String>>> {
    let volumes: HashSet<_> = docs
        .iter()
        .map(|d| &d.volume)
        .filter(|v| !v.is_empty())
        .collect();
    let mut allowed = HashMap::new();
    for volume in volumes {
        match files.list(access, volume).await {
            Ok(found) => {
                allowed.insert(volume.clone(), found.into_iter().map(|f| f.path).collect());
            }
            Err(Error::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(allowed)
}

pub struct SearchAccess<'a> {
    /// Where documents imported from volumes came from; none when the server keeps no files.
    pub files: Option<&'a dyn Files>,
    pub token: &'a str,
    pub workspace: &'a str,
    pub catalogs: Option<&'a [String]>,
}

impl KnowledgeApi {
    pub async fn search(
        &self,
        access: &SearchAccess<'_>,
        id: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Match>> {
        let docs = self.store.documents(access.workspace, id).await?;
        // A passage from a volume is given only to whoever can still see the file it came from.
        let files = match access.files {
            Some(files) => {
                let at = Access {
                    workspace: access.workspace,
                    token: access.token,
                    catalogs: access.catalogs,
                };
                allowed_files(files, &at, &docs).await?
            }
            None => HashMap::new(),
        };
        let mut vectors = embed(self.embedder.as_ref(), &[question.into()]).await?;
        let embedding = vectors.pop().ok_or_else(available)?;
        Ok(self
            .store
            .search(
                access.workspace,
                id,
                Search {
                    model: self.embedder.model(),
                    question,
                    embedding: &embedding,
                    limit,
                    files: &files,
                },
            )
            .await?)
    }
}
