//! A workspace's files, as one contract (`Files`: list and read a volume) with two answers: Loamz Data's volumes, or — on a server
//! without Data — folders on this server's disk (`LocalFiles`), which members also upload to here. A "volume" is a named folder.

use std::{io::Write as _, path::Path, sync::Arc};

use async_trait::async_trait;
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Path as UrlPath, State},
    handler::Handler as _,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use cap_std::{ambient_authority, fs::Dir};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    data::Data,
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
};

/// One file that may be written here or read for an import.
pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
/// A listing: more files than this in one volume is refused.
const MAX_LISTED: usize = 5000;
/// A listing from Data.
const MAX_LISTING_BYTES: usize = 4 * 1024 * 1024;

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

/// A volume's name as a folder.
fn volume_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

// ---------------------------------------------------------------- Loamz Data

fn volume_url(data: &Data, ws: &str, volume: &str) -> Result<reqwest::Url> {
    if !clean_path(volume) || volume.contains('/') {
        return Err(Error::Invalid("name a volume id".into()));
    }
    let mut url = reqwest::Url::parse(data.base()).map_err(|_| Error::Internal)?;
    url.path_segments_mut()
        .map_err(|()| Error::Internal)?
        .pop_if_empty()
        .extend(["api", "v1", "workspaces", ws, "volumes", volume, "files"]);
    Ok(url)
}

async fn data_get(
    data: &Data,
    access: &Access<'_>,
    url: reqwest::Url,
    max: usize,
) -> Result<Vec<u8>> {
    let mut request = data.http().get(url).bearer_auth(access.token);
    if let Some(catalogs) = access.catalogs {
        request = request.header("X-Loamz-Catalogs", catalogs.join(","));
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| Error::Unavailable("Data is not available".into()))?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 | 404 => return Err(Error::NotFound),
        _ => {
            return Err(Error::Unavailable(
                "Data did not return volume files".into(),
            ));
        }
    }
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

#[derive(Deserialize)]
struct Listing {
    items: Vec<FileEntry>,
}

#[async_trait]
impl Files for Data {
    async fn list(&self, access: &Access<'_>, volume: &str) -> Result<Vec<FileEntry>> {
        let url = volume_url(self, access.workspace, volume)?;
        let bytes = data_get(self, access, url, MAX_LISTING_BYTES).await?;
        serde_json::from_slice::<Listing>(&bytes)
            .map(|listing| listing.items)
            .map_err(|_| Error::Unavailable("Data returned an invalid file list".into()))
    }

    async fn read(
        &self,
        access: &Access<'_>,
        volume: &str,
        path: &str,
        max: usize,
    ) -> Result<Vec<u8>> {
        let mut url = volume_url(self, access.workspace, volume)?;
        url.path_segments_mut()
            .map_err(|()| Error::Internal)?
            .extend(path.split('/'));
        data_get(self, access, url, max).await
    }
}

// ---------------------------------------------------------------- This server's disk

/// Folders under one root: `<root>/<workspace>/<volume>/<path>`. Every access goes through a handle on the volume's folder
/// (`cap-std`), so no path or link can lead outside it, whatever wrote the folder.
#[derive(Clone)]
pub struct LocalFiles {
    root: Arc<Dir>,
    /// The most one workspace may keep.
    quota: u64,
}

fn io(error: &std::io::Error) -> Error {
    if error.kind() == std::io::ErrorKind::NotFound {
        return Error::NotFound;
    }
    tracing::warn!(%error, "files");
    // A link out of the folder, a folder where a file is wanted: nothing of that kind is there to give.
    Error::NotFound
}

/// Folders deeper than this are not walked: whoever fills a folder must not be able to exhaust the stack.
const MAX_DEPTH: usize = 32;

/// Everything under `dir`, links left out.
fn walk(dir: &Dir, prefix: &str, depth: usize, found: &mut Vec<FileEntry>) -> std::io::Result<()> {
    for entry in dir.entries()? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let kind = entry.file_type()?;
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if kind.is_dir() && depth < MAX_DEPTH {
            walk(&entry.open_dir()?, &path, depth + 1, found)?;
        } else if kind.is_file() && found.len() <= MAX_LISTED {
            found.push(FileEntry {
                path,
                size: entry.metadata()?.len(),
            });
        }
    }
    Ok(())
}

/// The bytes of every file under `dir`, links left out. Counts them all, however many; a tree too deep to walk counts as full.
fn size_of(dir: Dir) -> std::io::Result<u64> {
    let mut total = 0u64;
    let mut pending = vec![(dir, 0)];
    while let Some((dir, depth)) = pending.pop() {
        for entry in dir.entries()? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if depth == MAX_DEPTH {
                    return Ok(u64::MAX);
                }
                pending.push((entry.open_dir()?, depth + 1));
            } else if kind.is_file() {
                total = total.saturating_add(entry.metadata()?.len());
            }
        }
    }
    Ok(total)
}

impl LocalFiles {
    /// Opens (making it if needed) the folder everything lives under.
    pub fn new(root: &Path, quota: u64) -> std::io::Result<Self> {
        std::fs::create_dir_all(root)?;
        Ok(Self {
            root: Arc::new(Dir::open_ambient_dir(root, ambient_authority())?),
            quota,
        })
    }

    fn volume(&self, workspace: &str, volume: &str, make: bool) -> Result<Dir> {
        if !volume_name(workspace) || !volume_name(volume) {
            return Err(Error::Invalid(
                "a volume is 1 to 64 letters, digits, dots, dashes and underscores".into(),
            ));
        }
        if make {
            self.root
                .create_dir_all(Path::new(workspace).join(volume))
                .map_err(|e| io(&e))?;
        }
        // One step at a time, each held inside the one before: a workspace cannot reach another's.
        self.root
            .open_dir(workspace)
            .and_then(|w| w.open_dir(volume))
            .map_err(|e| io(&e))
    }

    fn used(&self, workspace: &str) -> Result<u64> {
        match self.root.open_dir(workspace) {
            Ok(dir) => size_of(dir).map_err(|e| io(&e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(io(&e)),
        }
    }

    /// Makes a volume if it is not there, and says whether the workspace is within its quota.
    pub async fn prepare(&self, workspace: &str, volume: &str) -> Result<()> {
        let (workspace, volume) = (workspace.to_owned(), volume.to_owned());
        self.off(move |f| {
            if f.used(&workspace)? > f.quota {
                return Err(Error::Exhausted(
                    "the workspace's file storage is full".into(),
                ));
            }
            f.volume(&workspace, &volume, true).map(drop)
        })
        .await
    }

    /// Deletes a volume and everything in it; one that is not there is already deleted.
    pub async fn remove_volume(&self, workspace: &str, volume: &str) -> Result<()> {
        let (workspace, volume) = (workspace.to_owned(), volume.to_owned());
        self.off(move |f| match f.volume(&workspace, &volume, false) {
            Ok(dir) => dir.remove_open_dir_all().map_err(|e| io(&e)),
            Err(Error::NotFound) => Ok(()),
            Err(e) => Err(e),
        })
        .await
    }

    fn list_now(&self, workspace: &str, volume: &str) -> Result<Vec<FileEntry>> {
        let dir = self.volume(workspace, volume, false)?;
        let mut found = Vec::new();
        walk(&dir, "", 0, &mut found).map_err(|e| io(&e))?;
        if found.len() > MAX_LISTED {
            return Err(Error::Invalid(format!(
                "a volume of more than {MAX_LISTED} files is not listed"
            )));
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(found)
    }

    fn read_now(&self, workspace: &str, volume: &str, path: &str, max: usize) -> Result<Vec<u8>> {
        if !clean_path(path) {
            return Err(Error::Invalid("invalid file path".into()));
        }
        let dir = self.volume(workspace, volume, false)?;
        let meta = dir.metadata(path).map_err(|e| io(&e))?;
        // Opening a pipe would wait for ever; only files are read.
        if !meta.is_file() {
            return Err(Error::NotFound);
        }
        let size = meta.len();
        if usize::try_from(size).map_or(true, |size| size > max) {
            return Err(Error::Invalid("the file is too large".into()));
        }
        dir.read(path).map_err(|e| io(&e))
    }

    fn write_now(&self, workspace: &str, volume: &str, path: &str, bytes: &[u8]) -> Result<()> {
        if !clean_path(path) {
            return Err(Error::Invalid("invalid file path".into()));
        }
        if self.used(workspace)?.saturating_add(bytes.len() as u64) > self.quota {
            return Err(Error::Exhausted(
                "the workspace's file storage is full".into(),
            ));
        }
        let dir = self.volume(workspace, volume, true)?;
        let target = Path::new(path);
        if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
            dir.create_dir_all(parent).map_err(|e| io(&e))?;
        }
        // Written beside and moved into place: a reader never sees half a file.
        let partial = target.with_file_name(format!(".{}.part", uuid::Uuid::new_v4()));
        let result = dir
            .create(&partial)
            .and_then(|mut file| file.write_all(bytes))
            .and_then(|()| dir.rename(&partial, &dir, target));
        if result.is_err() {
            let _ = dir.remove_file(&partial);
        }
        result.map_err(|e| io(&e))
    }

    fn delete_now(&self, workspace: &str, volume: &str, path: &str) -> Result<()> {
        if !clean_path(path) {
            return Err(Error::Invalid("invalid file path".into()));
        }
        self.volume(workspace, volume, false)?
            .remove_file(path)
            .map_err(|e| io(&e))
    }

    /// Disk work away from the threads that answer requests.
    async fn off<T: Send + 'static>(
        &self,
        work: impl FnOnce(Self) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let files = self.clone();
        tokio::task::spawn_blocking(move || work(files))
            .await
            .map_err(|_| Error::Internal)?
    }
}

#[async_trait]
impl Files for LocalFiles {
    async fn list(&self, access: &Access<'_>, volume: &str) -> Result<Vec<FileEntry>> {
        let (workspace, volume) = (access.workspace.to_owned(), volume.to_owned());
        self.off(move |f| f.list_now(&workspace, &volume)).await
    }

    async fn read(
        &self,
        access: &Access<'_>,
        volume: &str,
        path: &str,
        max: usize,
    ) -> Result<Vec<u8>> {
        let (workspace, volume, path) = (
            access.workspace.to_owned(),
            volume.to_owned(),
            path.to_owned(),
        );
        self.off(move |f| f.read_now(&workspace, &volume, &path, max))
            .await
    }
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
    app.local_files.as_ref().ok_or(Error::NotFound)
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
