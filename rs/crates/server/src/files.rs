//! A workspace's files, as one contract (`Files`: list and read a volume), and the API for uploading where the server keeps them
//! itself. A "volume" is a named folder. Who implements the contract is the platform's choice.

use async_trait::async_trait;
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Path as UrlPath, State},
    handler::Handler as _,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    platform::LocalFiles,
    state::Shared,
};

/// One file that may be written here or read for an import.
pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FileEntry {
    /// From the volume's root, with `/` between parts.
    pub path: String,
    pub size: u64,
}

/// Who is looking, where. `token` and `catalogs` are what Data is asked with; a local folder needs neither.
pub struct Access<'a> {
    pub workspace: &'a str,
    pub token: &'a str,
    pub catalogs: Option<&'a [String]>,
}

#[async_trait]
pub trait Files: Send + Sync {
    /// The files of a volume. `NotFound` when there is no such volume, or the person may not see it.
    async fn list(&self, access: &Access<'_>, volume: &str) -> Result<Vec<FileEntry>>;

    /// A file's bytes, at most `max`.
    async fn read(
        &self,
        access: &Access<'_>,
        volume: &str,
        path: &str,
        max: usize,
    ) -> Result<Vec<u8>>;
}

/// A path inside a volume: parts that are plain names, so it cannot climb out.
#[must_use]
pub fn clean_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && path.split('/').all(|part| {
            !part.is_empty()
                && !matches!(part, "." | "..")
                && !part.contains('\\')
                && !part.chars().any(char::is_control)
        })
}

// ---------------------------------------------------------------- The API of the local files

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct VolumePath {
    ws: String,
    /// The volume's name.
    volume: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct FilePath {
    ws: String,
    volume: String,
    /// From the volume's root; may have `/` between parts.
    path: String,
}

#[derive(Serialize, ToSchema)]
struct FileList {
    items: Vec<FileEntry>,
}

fn local(app: &Shared) -> Result<&LocalFiles> {
    app.platform.uploads().ok_or(Error::NotFound)
}

/// A conversation's folder is for the person whose conversation it is; to anyone else it does not exist.
async fn own(app: &Shared, m: &Member, volume: &str) -> Result<()> {
    let Some(thread) = volume.strip_prefix(crate::code::CONVERSATION_PREFIX) else {
        return Ok(());
    };
    app.threads
        .get(&m.ws, &m.caller.subject, thread)
        .await?
        .map(drop)
        .ok_or(Error::NotFound)
}

fn writer(m: &Member) -> Result<()> {
    if m.standing.may_build() {
        Ok(())
    } else {
        Err(Error::Invalid("a viewer cannot change files".into()))
    }
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/files/{volume}", operation_id = "files_list", tag = "files", params(VolumePath),
    summary = "The files of a volume (a server without Loamz Data).",
    responses((status = 200, description = "The files.", body = FileList), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "No such volume, or this server keeps no files.", body = Problem, content_type = "application/problem+json"))
)]
async fn list(
    State(app): State<Shared>,
    m: Member,
    UrlPath((_, volume)): UrlPath<(String, String)>,
) -> Result<Json<FileList>> {
    own(&app, &m, &volume).await?;
    let (ws, files) = (m.ws.clone(), local(&app)?);
    // A conversation's folder is made when something is first put in it; until then it is empty, not missing.
    let conversation = volume.starts_with(crate::code::CONVERSATION_PREFIX);
    let items = match files.off(move |f| f.list_now(&ws, &volume)).await {
        Err(Error::NotFound) if conversation => vec![],
        listed => listed?,
    };
    Ok(Json(FileList { items }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/files/{volume}/{path}", operation_id = "files_write", tag = "files", params(FilePath), request_body(content = crate::http::Binary, content_type = "application/octet-stream"),
    summary = "Write a file (at most 20 MiB), replacing one of the same name. Members.",
    responses(
        (status = 204, description = "Written."),
        (status = 400, description = "The path is not valid, or the caller may only read.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "This server keeps no files.", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "The workspace's file storage is full.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn write(
    State(app): State<Shared>,
    m: Member,
    UrlPath((_, volume, path)): UrlPath<(String, String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    writer(&m)?;
    own(&app, &m, &volume).await?;
    let files = local(&app)?;
    let target = format!("{volume}/{path}");
    let (ws, size) = (m.ws.clone(), body.len());
    files
        .off(move |f| f.write_now(&ws, &volume, &path, &body))
        .await?;
    app.audit
        .note(
            &m.ws,
            &m.caller.subject,
            "file.write",
            &target,
            &format!("{size} bytes"),
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/files/{volume}/{path}", operation_id = "files_read", tag = "files", params(FilePath),
    summary = "A file's bytes, as a download.",
    responses((status = 200, description = "The bytes.", body = crate::http::Binary, content_type = "application/octet-stream"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "No such file.", body = Problem, content_type = "application/problem+json"))
)]
async fn read(
    State(app): State<Shared>,
    m: Member,
    UrlPath((_, volume, path)): UrlPath<(String, String, String)>,
) -> Result<Response> {
    own(&app, &m, &volume).await?;
    let (ws, files) = (m.ws.clone(), local(&app)?);
    let bytes = files
        .off(move |f| f.read_now(&ws, &volume, &path, MAX_FILE_BYTES))
        .await?;
    // Always a download: a page someone uploaded must not run as this site.
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CONTENT_DISPOSITION, "attachment"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/files/{volume}/{path}", operation_id = "files_delete", tag = "files", params(FilePath),
    summary = "Delete a file. Members.",
    responses((status = 204, description = "Deleted."), (status = 400, description = "The caller may only read.", body = Problem, content_type = "application/problem+json"), (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"), (status = 404, description = "No such file.", body = Problem, content_type = "application/problem+json"))
)]
async fn remove(
    State(app): State<Shared>,
    m: Member,
    UrlPath((_, volume, path)): UrlPath<(String, String, String)>,
) -> Result<StatusCode> {
    writer(&m)?;
    own(&app, &m, &volume).await?;
    let files = local(&app)?;
    let target = format!("{volume}/{path}");
    let ws = m.ws.clone();
    files
        .off(move |f| f.delete_now(&ws, &volume, &path))
        .await?;
    app.audit
        .note(&m.ws, &m.caller.subject, "file.delete", &target, "")
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn routes() -> Routes {
    let file = "/api/v1/workspaces/{ws}/files/{volume}/{*path}";
    Routes::new()
        .get("/api/v1/workspaces/{ws}/files/{volume}", list)
        .put(file, write.layer(DefaultBodyLimit::max(MAX_FILE_BYTES)))
        .get(file, read)
        .delete(file, remove)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(list, write, read, remove), components(schemas(Problem)))]
pub struct Doc;
