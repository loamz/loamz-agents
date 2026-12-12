//! The HTTP side of knowledge: reads requests, builds responses.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
};
use loamz_agents_stores::{Collection, Document, ImportJob, Match, Saved};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{
    import::{Importing, Incomplete, LeftOut, Report},
    service::{MAX_FILES, MAX_TEXT, SearchAccess, allowed_files, collection, index, label},
};
use crate::{
    error::{Error, Result},
    files::{Access, clean_path},
    http::Routes,
    member::Member,
    state::Shared,
};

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
pub(super) struct PassageView {
    source: String,
    text: String,
    /// The page of the original it starts on, from 1, when the original has pages.
    page: Option<u32>,
    score: f64,
}

impl From<Match> for PassageView {
    fn from(value: Match) -> Self {
        Self {
            source: value.source,
            text: value.text,
            page: value.page,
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
    let files = app.platform.files().ok_or_else(|| {
        Error::Invalid(
            "this server keeps no files to import; add the text of a document instead".into(),
        )
    })?;
    let credential = app.platform.act_for(&m.caller).await?;
    let access = Access {
        workspace: &m.ws,
        token: credential.token(),
        catalogs: None,
    };
    let listed = match files.list(&access, &req.volume).await {
        Err(Error::NotFound) => return Err(app.platform.volume_missing()),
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
        token: credential.token().to_owned(),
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
    let allowed = match app.platform.files() {
        Some(files) if docs.iter().any(|d| !d.volume.is_empty()) => {
            let credential = app.platform.act_for(&m.caller).await?;
            let access = Access {
                workspace: &m.ws,
                token: credential.token(),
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
    let credential = app.platform.act_for(&m.caller).await?;
    let files = app.platform.files();
    let access = SearchAccess {
        files: files.as_deref(),
        token: credential.token(),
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
