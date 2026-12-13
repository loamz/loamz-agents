//! The files this server keeps itself: folders on its disk, that members upload to and the agent's Python writes to.

use std::{io::Write as _, path::Path, sync::Arc};

use cap_std::{ambient_authority, fs::Dir};
use loamz_agents_integration::{FileEntry, clean_path};

use crate::error::{Error, Result};

/// A volume of more files than this is not listed.
const MAX_LISTED: usize = 5000;
/// Folders deeper than this are not walked: whoever fills a folder must not be able to exhaust the stack.
const MAX_DEPTH: usize = 32;
const MAX_VOLUME_NAME_BYTES: usize = 64;

/// A volume's name as a folder.
fn volume_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_VOLUME_NAME_BYTES
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Folders under one root: `<root>/<workspace>/<volume>/<path>`. Every access goes through a handle on the volume's folder
/// (`cap-std`), so no path or link can lead outside it, whatever wrote the folder.
#[derive(Clone)]
pub struct LocalFiles {
    root: Arc<Dir>,
    quota: u64, // Bytes that one workspace may keep
}

fn io(error: &std::io::Error) -> Error {
    if error.kind() == std::io::ErrorKind::NotFound {
        return Error::NotFound;
    }
    tracing::warn!(%error, "files");
    // A link out of the folder, a folder where a file is wanted: nothing of that kind is there to give.
    Error::NotFound
}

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

    /// The files of a volume, by path.
    pub async fn list(&self, workspace: &str, volume: &str) -> Result<Vec<FileEntry>> {
        let (workspace, volume) = (workspace.to_owned(), volume.to_owned());
        self.off(move |f| f.list_now(&workspace, &volume)).await
    }

    /// A file's content, at most `max_bytes`.
    pub async fn read(
        &self,
        workspace: &str,
        volume: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        let (workspace, volume) = (workspace.to_owned(), volume.to_owned());
        let path = path.to_owned();
        self.off(move |f| f.read_now(&workspace, &volume, &path, max_bytes))
            .await
    }

    /// Writes a file, in place of one with the same path. The volume is made when it is not there.
    pub async fn write(
        &self,
        workspace: &str,
        volume: &str,
        path: &str,
        content: impl AsRef<[u8]> + Send + 'static,
    ) -> Result<()> {
        let (workspace, volume) = (workspace.to_owned(), volume.to_owned());
        let path = path.to_owned();
        self.off(move |f| f.write_now(&workspace, &volume, &path, content.as_ref()))
            .await
    }

    pub async fn delete(&self, workspace: &str, volume: &str, path: &str) -> Result<()> {
        let (workspace, volume) = (workspace.to_owned(), volume.to_owned());
        let path = path.to_owned();
        self.off(move |f| f.delete_now(&workspace, &volume, &path))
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

    fn read_now(
        &self,
        workspace: &str,
        volume: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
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
        if usize::try_from(size).map_or(true, |size| size > max_bytes) {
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
