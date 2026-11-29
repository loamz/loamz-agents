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
use loamz_agents_stores::{Collection, Document, IndexedDocument, Knowledge, Match, Saved, Search};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    data::Data,
    error::{Error, Result},
    http::Routes,
    member::Member,
    state::Shared,
};

const MAX_TEXT: usize = 128 * 1024;
const MAX_FILES: usize = 32;
/// One file to import, and all of one import together.
const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
const MAX_IMP_BYTES: usize = 100 * 1024 * 1024;
/// A file listing.
const MAX_LISTING_BYTES: usize = 4 * 1024 * 1024;
/// Passages one document may become: a collection is searched in memory, so this bounds it.
const MAX_PASSAGES: usize = 1000;
const MAX_EMBED_BATCH: usize = 32;

#[derive(Clone)]
pub struct KnowledgeApi {
    pub store: Knowledge,
    pub embedder: Arc<dyn Embedder>,
    /// Turns the files of an import into text.
    pub reader: Arc<dyn DocumentReader>,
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

fn clean_path(path: &str) -> bool {
    path.len() <= 512
        && path.split('/').all(|part| {
            !part.is_empty()
                && !matches!(part, "." | "..")
                && !part.contains('\\')
                && !part.chars().any(char::is_control)
        })
}

fn files_url(data: &Data, ws: &str, volume: &str) -> Result<reqwest::Url> {
    let mut url = reqwest::Url::parse(data.base()).map_err(|_| Error::Internal)?;
    url.path_segments_mut()
        .map_err(|()| Error::Internal)?
        .pop_if_empty()
        .extend(["api", "v1", "workspaces", ws, "volumes", volume, "files"]);
    Ok(url)
}

async fn data_get(
    data: &Data,
    token: &str,
    url: reqwest::Url,
    catalogs: Option<&[String]>,
) -> Result<reqwest::Response> {
    let request = data.http().get(url).bearer_auth(token);
    let request = if let Some(catalogs) = catalogs {
        request.header("X-Loamz-Catalogs", catalogs.join(","))
    } else {
        request
    };
    let response = request
        .send()
        .await
        .map_err(|_| Error::Unavailable("Data is not available".into()))?;
    match response.status().as_u16() {
        200 => Ok(response),
        401 | 403 | 404 => Err(Error::NotFound),
        _ => Err(Error::Unavailable(
            "Data did not return volume files".into(),
        )),
    }
}

#[derive(Deserialize)]
struct FileList {
    items: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    path: String,
    size: u64,
}

async fn limited(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Error::Unavailable("Data stopped sending the file".into()))?
    {
        if chunk.len() > max - bytes.len() {
            return Err(Error::Invalid("Data returned too much content".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn files(
    data: &Data,
    token: &str,
    url: reqwest::Url,
    catalogs: Option<&[String]>,
) -> Result<Vec<File>> {
    let response = data_get(data, token, url, catalogs).await?;
    let bytes = limited(response, MAX_LISTING_BYTES).await?;
    serde_json::from_slice::<FileList>(&bytes)
        .map(|listing| listing.items)
        .map_err(|_| Error::Unavailable("Data returned an invalid file list".into()))
}

/// A file an import did not index, and why.
#[derive(Serialize, ToSchema)]
struct LeftOut {
    path: String,
    reason: String,
}

/// A file indexed without some of its pages.
#[derive(Serialize, ToSchema)]
struct Incomplete {
    path: String,
    unread_pages: Vec<u32>,
}

#[derive(Serialize, ToSchema)]
struct Imported {
    documents: Vec<DocumentView>,
    /// Files in the folder that were not indexed; every one is named.
    left_out: Vec<LeftOut>,
    incomplete: Vec<Incomplete>,
}

/// What the files of an import became.
struct Gathered {
    docs: Vec<IndexedDocument>,
    left_out: Vec<LeftOut>,
    incomplete: Vec<Incomplete>,
}

/// Reads and indexes each selected file of `volume`, one after another. A file that cannot be read is left out and named; a service
/// that cannot be reached stops the import.
async fn gather(
    api: &KnowledgeApi,
    data: &Data,
    token: &str,
    base: &reqwest::Url,
    volume: &str,
    selected: Vec<File>,
) -> Result<Gathered> {
    let (mut docs, mut left_out, mut incomplete) = (Vec::new(), Vec::new(), Vec::new());
    let mut remaining = MAX_IMP_BYTES;
    for file in selected {
        let mut leave = |reason: &str| {
            left_out.push(LeftOut {
                path: file.path.clone(),
                reason: reason.to_owned(),
            });
        };
        if !api.reader.reads(&file.path) {
            leave("not a kind of file that is read");
            continue;
        }
        if usize::try_from(file.size).map_or(true, |size| size > MAX_FILE_BYTES.min(remaining)) {
            leave("too large");
            continue;
        }
        let mut url = base.clone();
        url.path_segments_mut()
            .map_err(|()| Error::Internal)?
            .extend(file.path.split('/'));
        let response = data_get(data, token, url, None).await?;
        let bytes = limited(response, remaining.min(MAX_FILE_BYTES)).await?;
        remaining -= bytes.len();
        let read = match api.reader.read(&file.path, bytes).await {
            Ok(read) => read,
            Err(ReadError::Unreadable(why)) => {
                leave(&why);
                continue;
            }
            Err(ReadError::Unavailable(why)) => return Err(Error::Unavailable(why)),
        };
        match index(
            api.embedder.as_ref(),
            &file.path,
            &read.text,
            volume,
            &file.path,
        )
        .await
        {
            Ok(doc) => docs.push(doc),
            Err(Error::Invalid(why)) => {
                leave(&why);
                continue;
            }
            Err(other) => return Err(other),
        }
        if !read.unread_pages.is_empty() {
            incomplete.push(Incomplete {
                path: file.path.clone(),
                unread_pages: read.unread_pages,
            });
        }
    }
    Ok(Gathered {
        docs,
        left_out,
        incomplete,
    })
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/collections/{id}/import", operation_id = "collections_import", tag = "knowledge", params(CollectionPath), request_body = Import,
    summary = "Index the files of a volume folder: text and Markdown, and with a document reader PDF, Office, OpenDocument, HTML, CSV, JSON and images.",
    description = "At most 32 files of 20 MiB each, 100 MiB together. A file that cannot be read is left out and named; the others are indexed. The call waits while files are read.",
    responses((status = 201, description = "What was indexed and what was left out.", body = Imported), (status = 404, description = "Collection or volume not found."), (status = 503, description = "The document reader, Data or the model provider is not reachable.")))]
async fn import(
    m: Member,
    Path(p): Path<CollectionPath>,
    State(app): State<Shared>,
    req: std::result::Result<Json<Import>, JsonRejection>,
) -> Result<(StatusCode, Json<Imported>)> {
    let api = &app.knowledge;
    if p.ws != m.ws {
        return Err(Error::NotFound);
    }
    collection(api, &m, &p.id, true).await?;
    let req = body(req)?;
    if !clean_path(&req.volume) || req.volume.contains('/') {
        return Err(Error::Invalid("name a volume id".into()));
    }
    let prefix = req.path.trim_end_matches('/');
    if !prefix.is_empty() && !clean_path(prefix) {
        return Err(Error::Invalid("invalid folder path".into()));
    }
    let data = app.data.as_ref().ok_or_else(|| {
        Error::Invalid(
            "importing from a volume needs Loamz Data; add the text of a document instead".into(),
        )
    })?;
    let token = data.token_for(&m.caller.token).await?;
    let base = files_url(data, &m.ws, &req.volume)?;
    let selected: Vec<_> = files(data, &token, base.clone(), None)
        .await?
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
    let Gathered {
        docs,
        left_out,
        incomplete,
    } = gather(api, data, &token, &base, &req.volume, selected).await?;
    let saved = api
        .store
        .replace_documents(&m.ws, &m.caller.subject, &p.id, &docs)
        .await?
        .ok_or(Error::NotFound)?;
    Ok((
        StatusCode::CREATED,
        Json(Imported {
            documents: saved.into_iter().map(Into::into).collect(),
            left_out,
            incomplete,
        }),
    ))
}

async fn allowed_files(
    data: &Data,
    token: &str,
    ws: &str,
    docs: &[Document],
    catalogs: Option<&[String]>,
) -> Result<HashMap<String, HashSet<String>>> {
    let volumes: HashSet<_> = docs
        .iter()
        .map(|d| &d.volume)
        .filter(|v| !v.is_empty())
        .collect();
    let mut allowed = HashMap::new();
    for volume in volumes {
        let url = files_url(data, ws, volume)?;
        match files(data, token, url, catalogs).await {
            Ok(files) => {
                allowed.insert(volume.clone(), files.into_iter().map(|f| f.path).collect());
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
    let allowed = match &app.data {
        Some(data) if docs.iter().any(|d| !d.volume.is_empty()) => {
            let token = data.token_for(&m.caller.token).await?;
            allowed_files(data, &token, &m.ws, &docs, None).await?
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
    /// Without Loamz Data no document comes from a volume, and there is nothing to ask it.
    pub data: Option<&'a Data>,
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
        let files = match access.data {
            Some(data) => {
                allowed_files(data, access.token, access.workspace, &docs, access.catalogs).await?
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
        data: app.data.as_deref(),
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
        .post(&format!("{one}/search"), search)
}

#[derive(OpenApi)]
#[openapi(paths(list, create, delete, documents, add, delete_document, import, search))]
pub struct Doc;

pub(crate) struct SearchTool {
    pub api: KnowledgeApi,
    pub data: Option<Arc<Data>>,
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
            data: self.data.as_deref(),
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
