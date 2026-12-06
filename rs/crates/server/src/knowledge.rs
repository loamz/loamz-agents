//! Workspace knowledge. A Data import keeps its source rights when it is read from the index.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
};
use loamz_agents_knowledge::{Chunker, DocumentReader, Embedder, ReadError, normalize};
use loamz_agents_stores::{
    Collection, Document, ImportJob, Imports, IndexedDocument, Knowledge, Match, Progress, Saved,
    Search,
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    files::{Access, FileEntry, Files, MAX_FILE_BYTES, clean_path},
    http::Routes,
    member::Member,
    state::Shared,
};

const MAX_TEXT: usize = 128 * 1024;
const MAX_FILES: usize = 2000;
/// How many files left out, and how many read in part, an import names; the counts are of all of them.
const MAX_NAMED: usize = 200;
/// How often a running import says it is alive.
const IMPORT_BEAT: Duration = Duration::from_secs(5);
/// Passages one document may become.
const MAX_PASSAGES: usize = 1000;
const MAX_EMBED_BATCH: usize = 32;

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

#[derive(IntoParams, Deserialize)]
#[into_params(parameter_in = Path)]
struct CollectionPath {
    ws: String,
    id: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams, Deserialize)]
#[into_params(parameter_in = Path)]
struct ImportPath {
    ws: String,
    id: String,
    import: String,
}

#[derive(IntoParams, Deserialize)]
#[into_params(parameter_in = Path)]
struct DocumentPath {
    ws: String,
    id: String,
    doc: String,
}

#[derive(Serialize, ToSchema)]
struct CollectionView {
    id: String,
    name: String,
    owner: String,
    created_ms: i64,
}

impl From<Collection> for CollectionView {
    fn from(value: Collection) -> Self {
        Self {
            id: value.id,
            name: value.name,
            owner: value.owner,
            created_ms: value.created_ms,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct DocumentView {
    id: String,
    source: String,
    content_hash: String,
    created_ms: i64,
}

impl From<Document> for DocumentView {
    fn from(value: Document) -> Self {
        Self {
            id: value.id,
            source: value.source,
            content_hash: value.content_hash,
            created_ms: value.created_ms,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct PassageView {
    source: String,
    text: String,
    score: f64,
}

impl From<Match> for PassageView {
    fn from(value: Match) -> Self {
        Self {
            source: value.source,
            text: value.text,
            score: value.score,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewCollection {
    name: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewDocument {
    source: String,
    text: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Import {
    volume: String,
    path: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Question {
    question: String,
    limit: Option<usize>,
}

fn body<T>(value: std::result::Result<Json<T>, JsonRejection>) -> Result<T> {
    value
        .map(|Json(value)| value)
        .map_err(|_| Error::Invalid("invalid request body".into()))
}

fn label(value: &str, max: usize) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(Error::Invalid("invalid name or source".into()));
    }
    Ok(value)
}

fn available() -> Error {
    Error::Unavailable("embeddings are not available".into())
}

async fn embed(embedder: &dyn Embedder, texts: &[String]) -> Result<Vec<Vec<f32>>> {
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

async fn index(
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

async fn collection(api: &KnowledgeApi, m: &Member, id: &str, write: bool) -> Result<()> {
    api.store
        .get(&m.ws, id)
        .await?
        .filter(|c| !write || (m.standing.may_build() && c.owner == m.caller.subject))
        .ok_or(Error::NotFound)?;
    Ok(())
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/collections", operation_id = "collections_list", tag = "knowledge", params(WorkspacePath),
    responses((status = 200, description = "Collections by name.", body = [CollectionView]), (status = 404, description = "Workspace not found.")))]
async fn list(m: Member, State(app): State<Shared>) -> Result<Json<Vec<CollectionView>>> {
    let api = &app.knowledge;
    Ok(Json(
        api.store
            .list(&m.ws)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/collections", operation_id = "collections_create", tag = "knowledge", params(WorkspacePath), request_body = NewCollection,
    responses((status = 201, description = "The collection.", body = CollectionView), (status = 404, description = "Workspace not found."), (status = 409, description = "Name already in use.")))]
async fn create(
    m: Member,
    State(app): State<Shared>,
    req: std::result::Result<Json<NewCollection>, JsonRejection>,
) -> Result<(StatusCode, Json<CollectionView>)> {
    let api = &app.knowledge;
    if !m.standing.may_build() {
        return Err(Error::NotFound);
    }
    let req = body(req)?;
    let name = label(&req.name, 128)?;
    match api.store.create(&m.ws, &m.caller.subject, name).await? {
        Saved::Done(c) => Ok((StatusCode::CREATED, Json(c.into()))),
        Saved::NameTaken => Err(Error::Conflict("a collection with that name exists".into())),
    }
}

#[utoipa::path(delete, path = "/api/v1/workspaces/{ws}/collections/{id}", operation_id = "collections_delete", tag = "knowledge", params(CollectionPath),
    responses((status = 204, description = "Deleted."), (status = 404, description = "Collection not found.")))]
async fn delete(
    m: Member,
    Path(p): Path<CollectionPath>,
    State(app): State<Shared>,
) -> Result<StatusCode> {
    let api = &app.knowledge;
    if p.ws != m.ws
        || !m.standing.may_build()
        || !api.store.delete(&m.ws, &m.caller.subject, &p.id).await?
    {
        return Err(Error::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/collections/{id}/documents", operation_id = "collections_add_document", tag = "knowledge", params(CollectionPath), request_body = NewDocument,
    responses((status = 201, description = "The indexed document.", body = DocumentView), (status = 404, description = "Collection not found.")))]
async fn add(
    m: Member,
    Path(p): Path<CollectionPath>,
    State(app): State<Shared>,
    req: std::result::Result<Json<NewDocument>, JsonRejection>,
) -> Result<(StatusCode, Json<DocumentView>)> {
    let api = &app.knowledge;
    if p.ws != m.ws {
        return Err(Error::NotFound);
    }
    collection(api, &m, &p.id, true).await?;
    let req = body(req)?;
    if req.text.len() > MAX_TEXT {
        return Err(Error::Invalid("document exceeds 128 KiB".into()));
    }
    let doc = index(
        api.embedder.as_ref(),
        label(&req.source, 512)?,
        &req.text,
        "",
        "",
    )
    .await?;
    let saved = api
        .store
        .replace_documents(&m.ws, &m.caller.subject, &p.id, &[doc])
        .await?
        .ok_or(Error::NotFound)?
        .pop()
        .ok_or(Error::Internal)?;
    Ok((StatusCode::CREATED, Json(saved.into())))
}

#[utoipa::path(delete, path = "/api/v1/workspaces/{ws}/collections/{id}/documents/{doc}", operation_id = "collections_delete_document", tag = "knowledge", params(DocumentPath),
    responses((status = 204, description = "Deleted."), (status = 404, description = "Document not found.")))]
async fn delete_document(
    m: Member,
    Path(p): Path<DocumentPath>,
    State(app): State<Shared>,
) -> Result<StatusCode> {
    let api = &app.knowledge;
    if p.ws != m.ws
        || !m.standing.may_build()
        || !api
            .store
            .delete_document(&m.ws, &m.caller.subject, &p.id, &p.doc)
            .await?
    {
        return Err(Error::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// A file an import did not index, and why.
#[derive(Serialize, Deserialize, ToSchema)]
struct LeftOut {
    path: String,
    reason: String,
}

/// A file indexed without some of its pages.
#[derive(Serialize, Deserialize, ToSchema)]
struct Incomplete {
    path: String,
    unread_pages: Vec<u32>,
}

/// What an import has to say about files that did not go in whole.
#[derive(Default, Serialize, Deserialize)]
struct Report {
    left_out: Vec<LeftOut>,
    left_out_total: u64,
    incomplete: Vec<Incomplete>,
    incomplete_total: u64,
}

/// An import of a volume's files, as far as it has got.
#[derive(Serialize, ToSchema)]
struct ImportView {
    id: String,
    volume: String,
    path: String,
    /// `running`, `done` or `failed`.
    state: String,
    /// Files selected, and how many of them have been dealt with.
    total: i64,
    done: i64,
    indexed: i64,
    /// Files whose text had not changed since they were last indexed.
    unchanged: i64,
    /// The first files that were not indexed, and how many there are.
    left_out: Vec<LeftOut>,
    left_out_total: u64,
    incomplete: Vec<Incomplete>,
    incomplete_total: u64,
    /// Why a failed import stopped; what it had indexed stays.
    error: String,
    created_ms: i64,
    finished_ms: i64,
}

impl From<ImportJob> for ImportView {
    fn from(job: ImportJob) -> Self {
        let report: Report = serde_json::from_str(&job.report).unwrap_or_default();
        Self {
            id: job.id,
            volume: job.volume,
            path: job.path,
            state: job.state,
            total: job.total,
            done: job.done,
            indexed: job.indexed,
            unchanged: job.unchanged,
            left_out: report.left_out,
            left_out_total: report.left_out_total,
            incomplete: report.incomplete,
            incomplete_total: report.incomplete_total,
            error: job.error,
            created_ms: job.created_ms,
            finished_ms: job.finished_ms,
        }
    }
}

/// One import being worked on: whose it is, where its files are and what it may read them with.
struct Importing {
    api: KnowledgeApi,
    files: Arc<dyn Files>,
    workspace: String,
    owner: String,
    token: String,
    collection: String,
    job: String,
    volume: String,
}

/// What became of one file.
enum Outcome {
    Indexed(Box<IndexedDocument>, Vec<u32>),
    Unchanged(Vec<u32>),
    LeftOut(String),
}

impl Importing {
    /// One file, read and indexed. A file that cannot be read is left out and said why; a service that cannot be reached ends the
    /// import.
    async fn one(&self, file: &FileEntry) -> Result<Outcome> {
        if !self.api.reader.reads(&file.path) {
            return Ok(Outcome::LeftOut("not a kind of file that is read".into()));
        }
        if usize::try_from(file.size).map_or(true, |size| size > MAX_FILE_BYTES) {
            return Ok(Outcome::LeftOut("too large".into()));
        }
        let access = Access {
            workspace: &self.workspace,
            token: &self.token,
            catalogs: None,
        };
        let bytes = self
            .files
            .read(&access, &self.volume, &file.path, MAX_FILE_BYTES)
            .await?;
        let read = match self.api.reader.read(&file.path, bytes).await {
            Ok(read) => read,
            Err(ReadError::Unreadable(why)) => return Ok(Outcome::LeftOut(why)),
            Err(ReadError::Unavailable(why)) => return Err(Error::Unavailable(why)),
        };
        let known = self
            .api
            .store
            .indexed_hash(
                &self.collection,
                &self.volume,
                &file.path,
                self.api.embedder.model(),
            )
            .await?;
        if known.is_some_and(|hash| hash == IndexedDocument::hash(&read.text)) {
            return Ok(Outcome::Unchanged(read.unread_pages));
        }
        match index(
            self.api.embedder.as_ref(),
            &file.path,
            &read.text,
            &self.volume,
            &file.path,
        )
        .await
        {
            Ok(doc) => Ok(Outcome::Indexed(Box::new(doc), read.unread_pages)),
            Err(Error::Invalid(why)) => Ok(Outcome::LeftOut(why)),
            Err(other) => Err(other),
        }
    }

    /// Every file in turn, each saved as soon as it is read, so that what is done stays done.
    async fn all(&self, selected: Vec<FileEntry>) -> Result<()> {
        let mut report = Report::default();
        let mut at = Progress::default();
        for file in selected {
            let (unread, left_out) = match self.one(&file).await? {
                Outcome::Indexed(doc, unread) => {
                    // The collection can be deleted while it is being filled.
                    self.api
                        .store
                        .replace_documents(
                            &self.workspace,
                            &self.owner,
                            &self.collection,
                            std::slice::from_ref(&doc),
                        )
                        .await?
                        .ok_or(Error::NotFound)?;
                    at.indexed += 1;
                    (unread, None)
                }
                Outcome::Unchanged(unread) => {
                    at.unchanged += 1;
                    (unread, None)
                }
                Outcome::LeftOut(reason) => (vec![], Some(reason)),
            };
            if let Some(reason) = left_out {
                report.left_out_total += 1;
                if report.left_out.len() < MAX_NAMED {
                    report.left_out.push(LeftOut {
                        path: file.path.clone(),
                        reason,
                    });
                }
            }
            if !unread.is_empty() {
                report.incomplete_total += 1;
                if report.incomplete.len() < MAX_NAMED {
                    report.incomplete.push(Incomplete {
                        path: file.path,
                        unread_pages: unread,
                    });
                }
            }
            at.done += 1;
            let written = serde_json::to_string(&report).map_err(|_| Error::Internal)?;
            self.api.imports.progress(&self.job, at, &written).await?;
        }
        Ok(())
    }

    /// Runs the job to its end, saying all along that it is alive, also while it waits its turn.
    async fn run(self, selected: Vec<FileEntry>) {
        let (imports, job) = (self.api.imports.clone(), self.job.clone());
        let beating = tokio::spawn(async move {
            loop {
                tokio::time::sleep(IMPORT_BEAT).await;
                if let Err(error) = imports.beat(&job).await {
                    tracing::warn!(%error, "could not say an import is alive");
                }
            }
        });
        let result = match self.api.importing.clone().acquire_owned().await {
            Ok(_turn) => self.all(selected).await,
            Err(_) => Err(Error::Internal),
        };
        beating.abort();
        let why = result.err().map(|error| match error {
            Error::Unauthorized => "your sign-in expired; import again to continue".to_owned(),
            Error::NotFound => "the collection or a file is gone".to_owned(),
            other => other.to_string(),
        });
        if let Err(error) = self.api.imports.finish(&self.job, why.as_deref()).await {
            tracing::error!(%error, "could not record how an import ended");
        }
    }
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/collections/{id}/import", operation_id = "collections_import", tag = "knowledge", params(CollectionPath), request_body = Import,
    summary = "Start indexing the files of a volume folder: text and Markdown, and with a document reader PDF, Office, OpenDocument, HTML, CSV, JSON and images.",
    description = "At most 2000 files of 20 MiB each. The answer is the job; ask for it to see how far it has got. A file that cannot be read is left out and named; the others are indexed. A file whose text has not changed is not indexed again.",
    responses((status = 202, description = "The import has started.", body = ImportView), (status = 404, description = "Collection or volume not found."), (status = 409, description = "The collection is already being imported into."), (status = 503, description = "Data is not reachable.")))]
async fn import(
    m: Member,
    Path(p): Path<CollectionPath>,
    State(app): State<Shared>,
    req: std::result::Result<Json<Import>, JsonRejection>,
) -> Result<(StatusCode, Json<ImportView>)> {
    let api = &app.knowledge;
    if p.ws != m.ws {
        return Err(Error::NotFound);
    }
    collection(api, &m, &p.id, true).await?;
    let req = body(req)?;
    if !clean_path(&req.volume) || req.volume.contains('/') {
        return Err(Error::Invalid("name a volume id".into()));
    }
    // A conversation's folder is private; a collection is shared with the workspace.
    if req.volume.starts_with(crate::code::CONVERSATION_PREFIX) {
        return Err(Error::Invalid(
            "a conversation's files cannot be imported".into(),
        ));
    }
    let prefix = req.path.trim_end_matches('/');
    if !prefix.is_empty() && !clean_path(prefix) {
        return Err(Error::Invalid("invalid folder path".into()));
    }
    let files = app.files.clone().ok_or_else(|| {
        Error::Invalid(
            "this server keeps no files to import; add the text of a document instead".into(),
        )
    })?;
    let token = crate::tools::data_token(&app, &m.caller.token).await?;
    let access = Access {
        workspace: &m.ws,
        token: &token,
        catalogs: None,
    };
    let listed = match files.list(&access, &req.volume).await {
        // Data answers "not found" also when it may not be read, by the person or by this application acting for them.
        Err(Error::NotFound) if app.data.is_some() => {
            return Err(Error::Invalid(
                "the volume was not found, or may not be read: both you and the Loamz Agents application need READ VOLUME on it, with USE CATALOG and USE SCHEMA".into(),
            ));
        }
        listed => listed?,
    };
    let selected: Vec<_> = listed
        .into_iter()
        .filter(|f| clean_path(&f.path))
        .filter(|f| {
            prefix.is_empty()
                || f.path == prefix
                || f.path
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .collect();
    if selected.len() > MAX_FILES {
        return Err(Error::Invalid(format!(
            "import at most {MAX_FILES} files at once: name a smaller folder"
        )));
    }
    let total = i64::try_from(selected.len()).map_err(|_| Error::Internal)?;
    let job = api
        .imports
        .start(&m.ws, &p.id, &m.caller.subject, &req.volume, prefix, total)
        .await?
        .ok_or_else(|| Error::Conflict("the collection is already being imported into".into()))?;
    let work = Importing {
        api: api.clone(),
        files,
        workspace: m.ws.clone(),
        owner: m.caller.subject.clone(),
        token,
        collection: p.id,
        job: job.id.clone(),
        volume: req.volume,
    };
    tokio::spawn(work.run(selected));
    Ok((StatusCode::ACCEPTED, Json(job.into())))
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/collections/{id}/imports", operation_id = "collections_list_imports", tag = "knowledge", params(CollectionPath),
    summary = "The collection's latest imports, newest first. For its owner.",
    responses((status = 200, description = "The imports.", body = [ImportView]), (status = 404, description = "Collection not found.")))]
async fn imports(
    m: Member,
    Path(p): Path<CollectionPath>,
    State(app): State<Shared>,
) -> Result<Json<Vec<ImportView>>> {
    if p.ws != m.ws {
        return Err(Error::NotFound);
    }
    collection(&app.knowledge, &m, &p.id, true).await?;
    let jobs = app.knowledge.imports.list(&p.id).await?;
    Ok(Json(jobs.into_iter().map(Into::into).collect()))
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/collections/{id}/imports/{import}", operation_id = "collections_get_import", tag = "knowledge", params(ImportPath),
    summary = "How far one import has got. For the collection's owner.",
    responses((status = 200, description = "The import.", body = ImportView), (status = 404, description = "No such import.")))]
async fn import_status(
    m: Member,
    Path(p): Path<ImportPath>,
    State(app): State<Shared>,
) -> Result<Json<ImportView>> {
    if p.ws != m.ws {
        return Err(Error::NotFound);
    }
    collection(&app.knowledge, &m, &p.id, true).await?;
    let job = app
        .knowledge
        .imports
        .get(&p.id, &p.import)
        .await?
        .ok_or(Error::NotFound)?;
    Ok(Json(job.into()))
}

async fn allowed_files(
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

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/collections/{id}/documents", operation_id = "collections_list_documents", tag = "knowledge", params(CollectionPath),
    responses((status = 200, description = "Visible documents.", body = [DocumentView]), (status = 404, description = "Collection not found.")))]
async fn documents(
    m: Member,
    Path(p): Path<CollectionPath>,
    State(app): State<Shared>,
) -> Result<Json<Vec<DocumentView>>> {
    let api = &app.knowledge;
    if p.ws != m.ws {
        return Err(Error::NotFound);
    }
    collection(api, &m, &p.id, false).await?;
    let docs = api.store.documents(&m.ws, &p.id).await?;
    let allowed = match &app.files {
        Some(files) if docs.iter().any(|d| !d.volume.is_empty()) => {
            let token = crate::tools::data_token(&app, &m.caller.token).await?;
            let access = Access {
                workspace: &m.ws,
                token: &token,
                catalogs: None,
            };
            allowed_files(files.as_ref(), &access, &docs).await?
        }
        _ => HashMap::new(),
    };
    let visible = docs.into_iter().filter(|d| {
        d.volume.is_empty()
            || allowed
                .get(&d.volume)
                .is_some_and(|paths| paths.contains(&d.file_path))
    });
    Ok(Json(visible.map(Into::into).collect()))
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

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/collections/{id}/search", operation_id = "collections_search", tag = "knowledge", params(CollectionPath), request_body = Question,
    responses((status = 200, description = "Ranked passages.", body = [PassageView]), (status = 404, description = "Collection not found.")))]
async fn search(
    m: Member,
    Path(p): Path<CollectionPath>,
    State(app): State<Shared>,
    req: std::result::Result<Json<Question>, JsonRejection>,
) -> Result<Json<Vec<PassageView>>> {
    let api = &app.knowledge;
    if p.ws != m.ws {
        return Err(Error::NotFound);
    }
    collection(api, &m, &p.id, false).await?;
    let req = body(req)?;
    let question = label(&req.question, 4096)?;
    let token = crate::tools::data_token(&app, &m.caller.token).await?;
    let access = SearchAccess {
        files: app.files.as_deref(),
        token: &token,
        workspace: &m.ws,
        catalogs: None,
    };
    let hits = api
        .search(
            &access,
            &p.id,
            question,
            req.limit.unwrap_or(10).clamp(1, 50),
        )
        .await?;
    Ok(Json(hits.into_iter().map(Into::into).collect()))
}

#[must_use]
pub fn routes() -> Routes {
    let base = "/api/v1/workspaces/{ws}/collections";
    let one = format!("{base}/{{id}}");
    let docs = format!("{one}/documents");
    Routes::new()
        .get(base, list)
        .post(base, create)
        .delete(&one, delete)
        .get(&docs, documents)
        .post(&docs, add)
        .delete(&format!("{docs}/{{doc}}"), delete_document)
        .post(&format!("{one}/import"), import)
        .get(&format!("{one}/imports"), imports)
        .get(&format!("{one}/imports/{{import}}"), import_status)
        .post(&format!("{one}/search"), search)
}

#[derive(OpenApi)]
#[openapi(paths(
    list,
    create,
    delete,
    documents,
    add,
    delete_document,
    import,
    imports,
    import_status,
    search
))]
pub struct Doc;

pub(crate) struct SearchTool {
    pub api: KnowledgeApi,
    pub files: Option<Arc<dyn Files>>,
    pub token: String,
    pub workspace: String,
    pub catalogs: Vec<String>,
    pub collections: Vec<String>,
}

#[async_trait::async_trait]
impl loamz_agents_kernel::Tool for SearchTool {
    fn spec(&self) -> loamz_agents_kernel::ToolSpec {
        loamz_agents_kernel::ToolSpec {
            name: "search_knowledge".into(),
            description:
                "Find passages and their sources in the collections this agent can search.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {"question": {"type": "string"}},
                "required": ["question"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(
        &self,
        args: serde_json::Value,
    ) -> std::result::Result<String, loamz_agents_kernel::ToolError> {
        use loamz_agents_kernel::ToolError;
        let question = args["question"]
            .as_str()
            .and_then(|q| label(q, 4096).ok())
            .ok_or_else(|| ToolError("provide a question of up to 4096 bytes".into()))?;
        let access = SearchAccess {
            files: self.files.as_deref(),
            token: &self.token,
            workspace: &self.workspace,
            catalogs: Some(&self.catalogs),
        };
        let mut hits = Vec::new();
        for id in &self.collections {
            hits.extend(
                self.api
                    .search(&access, id, question, 5)
                    .await
                    .map_err(|_| ToolError("knowledge search did not finish".into()))?,
            );
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        let passages: Vec<PassageView> = hits.into_iter().take(10).map(Into::into).collect();
        let text = serde_json::to_string(&passages)
            .map_err(|_| ToolError("knowledge search could not return its answer".into()))?;
        Ok(crate::tools::clip(text))
    }
}
