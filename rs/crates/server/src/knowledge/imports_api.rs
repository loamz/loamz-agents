//! The HTTP side of imports: a volume's files into a collection, and how far that has got.

use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
};

use loamz_agents_stores::ImportJob;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{
    api::{CollectionPath, body},
    service::{self, collection},
};
use crate::{
    error::{Error, Result},
    files::VolumeName,
    http::Routes,
    member::Member,
    state::Shared,
};

#[derive(IntoParams, Deserialize)]
#[into_params(parameter_in = Path)]
struct ImportPath {
    ws: String,
    id: String,
    import: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Import {
    /// The connection the volume is in. Left out for a volume that this server keeps itself.
    connection_id: Option<String>,
    volume: String,
    /// A folder of the volume, or empty for all of it.
    path: String,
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

/// An import of a volume's files, as far as it has got.
#[derive(Serialize, ToSchema)]
struct ImportView {
    id: String,
    /// The connection the volume is in; none for a volume that this server keeps itself.
    connection_id: Option<String>,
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
        let left_out = job.report.left_out.into_iter().map(|file| LeftOut {
            path: file.path,
            reason: file.reason,
        });
        let incomplete = job.report.incomplete.into_iter().map(|file| Incomplete {
            path: file.path,
            unread_pages: file.unread_pages,
        });
        let source = VolumeName::parse(&job.volume);
        Self {
            id: job.id,
            connection_id: source.connection.map(str::to_owned),
            volume: source.volume.to_owned(),
            path: job.path,
            state: job.state,
            total: job.total,
            done: job.done,
            indexed: job.indexed,
            unchanged: job.unchanged,
            left_out: left_out.collect(),
            left_out_total: job.report.left_out_total,
            incomplete: incomplete.collect(),
            incomplete_total: job.report.incomplete_total,
            error: job.error,
            created_ms: job.created_ms,
            finished_ms: job.finished_ms,
        }
    }
}

#[utoipa::path(post, path = "/api/v1/workspaces/{ws}/collections/{id}/import", operation_id = "collections_import", tag = "knowledge", params(CollectionPath), request_body = Import,
    summary = "Start indexing the files of a volume folder: text and Markdown, and with a document reader PDF, Office, OpenDocument, HTML, CSV, JSON and images.",
    description = "At most 2000 files of 20 MiB each. The answer is the job; ask for it to see how far it has got. Files are read side by side, with the rights of the caller. One that cannot be read is left out and named; the others are indexed. A file whose text has not changed is not indexed again.",
    responses((status = 202, description = "The import has started.", body = ImportView), (status = 404, description = "Collection or volume not found."), (status = 409, description = "The collection is already being imported into."), (status = 503, description = "The connection is not reachable.")))]
async fn import(
    member: Member,
    Path(path): Path<CollectionPath>,
    State(app): State<Shared>,
    request: std::result::Result<Json<Import>, JsonRejection>,
) -> Result<(StatusCode, Json<ImportView>)> {
    if path.ws != member.ws {
        return Err(Error::NotFound);
    }
    collection(&app.knowledge, &member, &path.id, true).await?;
    let request = body(request)?;
    let job = service::start_import(
        &app,
        &member,
        &path.id,
        request.connection_id.as_deref(),
        &request.volume,
        &request.path,
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(job.into())))
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/collections/{id}/imports", operation_id = "collections_list_imports", tag = "knowledge", params(CollectionPath),
    summary = "The collection's latest imports, newest first. For its owner.",
    responses((status = 200, description = "The imports.", body = [ImportView]), (status = 404, description = "Collection not found.")))]
async fn imports(
    member: Member,
    Path(path): Path<CollectionPath>,
    State(app): State<Shared>,
) -> Result<Json<Vec<ImportView>>> {
    if path.ws != member.ws {
        return Err(Error::NotFound);
    }
    collection(&app.knowledge, &member, &path.id, true).await?;
    let jobs = app.knowledge.imports.list(&path.id).await?;
    Ok(Json(jobs.into_iter().map(Into::into).collect()))
}

#[utoipa::path(get, path = "/api/v1/workspaces/{ws}/collections/{id}/imports/{import}", operation_id = "collections_get_import", tag = "knowledge", params(ImportPath),
    summary = "How far one import has got. For the collection's owner.",
    responses((status = 200, description = "The import.", body = ImportView), (status = 404, description = "No such import.")))]
async fn import_status(
    member: Member,
    Path(path): Path<ImportPath>,
    State(app): State<Shared>,
) -> Result<Json<ImportView>> {
    if path.ws != member.ws {
        return Err(Error::NotFound);
    }
    collection(&app.knowledge, &member, &path.id, true).await?;
    let imports = &app.knowledge.imports;
    let job = imports.job(&path.import).await?;
    let job = job
        .filter(|job| job.collection == path.id)
        .ok_or(Error::NotFound)?;
    if job.state == "running" {
        // Whoever looks is here: files that waited for a server that is gone are read by this one.
        app.sign_ins.keep(&member.caller);
        imports
            .move_to_server(&job.id, app.runtime.server())
            .await?;
    }
    Ok(Json(job.into()))
}

#[must_use]
pub fn routes() -> Routes {
    let one = "/api/v1/workspaces/{ws}/collections/{id}";
    Routes::new()
        .post(&format!("{one}/import"), import)
        .get(&format!("{one}/imports"), imports)
        .get(&format!("{one}/imports/{{import}}"), import_status)
}

#[derive(OpenApi)]
#[openapi(paths(import, imports, import_status))]
pub struct Doc;
