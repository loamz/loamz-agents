//! What knowledge does: chunking, embedding and searching, and what a person may still see of an import. Knows nothing of HTTP.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use loamz_agents_integration::clean_path;
use loamz_agents_knowledge::{Chunker, DocumentReader, Embedder, normalize};
use loamz_agents_stores::{
    Document, ImportFile, Imports, IndexedDocument, Knowledge, Match, Search,
};

use crate::{
    error::{Error, Result},
    files::{VolumeName, VolumeReader},
    member::Member,
    state::Shared,
};

pub(crate) const MAX_TEXT: usize = 128 * 1024;

pub(crate) const MAX_FILES: usize = 2000;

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

/// The files behind the documents that whoever reads may still see, by volume.
pub(crate) async fn allowed_files(
    volumes_of: &VolumeReader,
    docs: &[Document],
) -> Result<HashMap<String, HashSet<String>>> {
    let volumes: HashSet<_> = docs
        .iter()
        .map(|d| &d.volume)
        .filter(|v| !v.is_empty())
        .collect();
    let mut allowed = HashMap::new();
    for volume in volumes {
        match volumes_of.list(volume).await {
            Ok(found) => {
                allowed.insert(volume.clone(), found.into_iter().map(|f| f.path).collect());
            }
            Err(Error::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(allowed)
}

impl KnowledgeApi {
    pub async fn search(
        &self,
        workspace: &str,
        volumes: &VolumeReader,
        id: &str,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Match>> {
        // A passage from a volume is given only to whoever can still see the file it came from.
        let docs = self.store.documents(workspace, id).await?;
        let files = allowed_files(volumes, &docs).await?;
        let mut vectors = embed(self.embedder.as_ref(), &[question.into()]).await?;
        let embedding = vectors.pop().ok_or_else(available)?;
        Ok(self
            .store
            .search(
                workspace,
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

struct ImportSource<'a> {
    volume: String,
    prefix: &'a str,
    files: Vec<ImportFile>,
}

/// Select the files once so the job can persist its exact input list.
async fn select_import_files<'a>(
    app: &Shared,
    member: &Member,
    connection: Option<&str>,
    volume_id: &str,
    folder: &'a str,
) -> Result<ImportSource<'a>> {
    if !clean_path(volume_id) || volume_id.contains('/') {
        return Err(Error::Invalid("name a volume id".into()));
    }

    // A conversation's folder is private; a collection is shared with the workspace.
    if connection.is_none() && volume_id.starts_with(crate::code::CONVERSATION_PREFIX) {
        return Err(Error::Invalid(
            "a conversation's files cannot be imported".into(),
        ));
    }
    let prefix = folder.trim_end_matches('/');
    if !prefix.is_empty() && !clean_path(prefix) {
        return Err(Error::Invalid("invalid folder path".into()));
    }
    if connection.is_none() && app.files.is_none() {
        return Err(Error::Invalid(
            "this server keeps no files to import; add the text of a document instead".into(),
        ));
    }
    let volume = VolumeName {
        connection,
        volume: volume_id,
    }
    .to_string();
    let volumes = VolumeReader::for_person(app, &member.ws, &member.caller);
    let listed = match volumes.list(&volume).await {
        Err(Error::NotFound) => return Err(volumes.not_found(&volume).await),
        listed => listed?,
    };
    let inside = |path: &str| {
        let rest = path.strip_prefix(prefix);
        prefix.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let selected: Vec<_> = listed
        .into_iter()
        .filter(|file| clean_path(&file.path) && inside(&file.path))
        .map(|file| ImportFile {
            path: file.path,
            size: i64::try_from(file.size).unwrap_or(i64::MAX),
        })
        .collect();
    if selected.len() > MAX_FILES {
        return Err(Error::Invalid(format!(
            "import at most {MAX_FILES} files at once: name a smaller folder"
        )));
    }
    Ok(ImportSource {
        volume,
        prefix,
        files: selected,
    })
}

pub(super) async fn start_import(
    app: &Shared,
    member: &Member,
    collection: &str,
    connection: Option<&str>,
    volume: &str,
    path: &str,
) -> Result<loamz_agents_stores::ImportJob> {
    let source = select_import_files(app, member, connection, volume, path).await?;
    // The files are read here, for as long as the caller is signed in.
    app.sign_ins.keep(&member.caller);
    let new = loamz_agents_stores::NewImport {
        workspace: &member.ws,
        collection,
        owner: &member.caller.subject,
        server: app.runtime.server(),
        volume: &source.volume,
        path: source.prefix,
        files: &source.files,
    };
    let job = app.knowledge.imports.start(&new).await?;
    let job =
        job.ok_or_else(|| Error::Conflict("the collection is already being imported into".into()))?;
    Ok(job)
}
