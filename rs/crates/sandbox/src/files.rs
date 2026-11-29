//! File discovery and openat2 traversal adapted from Loamz Data's commit.rs. The host scans metadata only.

use std::{
    collections::BTreeMap,
    fs,
    os::fd::{AsRawFd, OwnedFd},
    path::{Path, PathBuf},
};

use rustix::{
    fs::{Dir, FileType, Mode, OFlags, ResolveFlags, fstat, open, openat2},
    mount::{UnmountFlags, mount_bind, unmount},
    process::{Gid, Uid},
};

use crate::{FileChange, Mount, model::Error, spec::Bind};

const MAX_ENTRIES: usize = 4096;
const MAX_DEPTH: usize = 8;
const MAX_FILES: usize = 1024;
const MAX_PATH_BYTES: usize = 256 << 10;

fn beneath() -> ResolveFlags {
    ResolveFlags::BENEATH
        | ResolveFlags::NO_SYMLINKS
        | ResolveFlags::NO_MAGICLINKS
        | ResolveFlags::NO_XDEV
}

pub fn directory(path: &Path) -> std::io::Result<OwnedFd> {
    Ok(open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )?)
}

fn resolve(root: &OwnedFd, path: &str) -> Result<OwnedFd, Error> {
    openat2(
        root,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
        beneath(),
    )
    .map_err(|e| match e {
        rustix::io::Errno::NOSYS | rustix::io::Errno::PERM => {
            tracing::error!(error = %e, "openat2 is unavailable");
            Error::Unavailable
        }
        _ => Error::Invalid,
    })
}

pub fn private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

/// A staging bind owns only the empty local mount point. Never recursively remove a staging bind.
struct Staged {
    target: PathBuf,
}

impl Staged {
    fn new(source: &OwnedFd, target: PathBuf) -> std::io::Result<Self> {
        private_dir(&target)?;
        let fd_path = format!("/proc/self/fd/{}", source.as_raw_fd());
        if let Err(error) = mount_bind(fd_path.as_str(), &target) {
            let _ = fs::remove_dir(&target);
            return Err(error.into());
        }
        Ok(Self { target })
    }
}

impl Staged {
    fn unmount(self) {
        if let Err(error) = unmount(&self.target, UnmountFlags::DETACH) {
            tracing::error!(%error, "could not unmount a sandbox staging directory");
            return;
        }
        let _ = fs::remove_dir(&self.target);
    }
}

pub struct Bundle {
    pub path: PathBuf,
    pub mounts: Vec<Bind>,
    pub workspace: Option<OwnedFd>,
    staged: Vec<Staged>,
    retain: bool,
}

impl Bundle {
    pub fn new(path: PathBuf, root: &OwnedFd, mounts: &[Mount], uid: u32) -> Result<Self, Error> {
        private_dir(&path).map_err(runtime_error)?;
        let mut bundle = Self {
            path,
            mounts: Vec::new(),
            workspace: None,
            staged: Vec::new(),
            retain: false,
        };
        for mount in mounts {
            let fd = resolve(root, &mount.source)?;
            bundle.stage(&fd, &mount.target, mount.read_only)?;
            if mount.target == "/workspace" {
                bundle.workspace = Some(fd);
            }
        }
        if bundle.workspace.is_none() {
            let own = bundle.path.join("workspace");
            private_dir(&own).map_err(runtime_error)?;
            if uid != rustix::process::geteuid().as_raw() {
                rustix::fs::chown(&own, Some(Uid::from_raw(uid)), Some(Gid::from_raw(uid)))
                    .map_err(|e| runtime_error(e.into()))?;
            }
            let fd = directory(&own).map_err(runtime_error)?;
            bundle.stage(&fd, "/workspace", false)?;
            bundle.workspace = Some(fd);
        }
        Ok(bundle)
    }

    pub fn preserve(&mut self) {
        self.retain = true;
    }

    fn stage(&mut self, source: &OwnedFd, target: &str, read_only: bool) -> Result<(), Error> {
        let path = self.path.join(format!("bind-{}", self.staged.len()));
        self.staged
            .push(Staged::new(source, path.clone()).map_err(runtime_error)?);
        self.mounts.push(Bind {
            source: path,
            target: target.into(),
            read_only,
        });
        Ok(())
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        if !self.retain {
            for staged in self.staged.drain(..) {
                staged.unmount();
            }
            clean_bundle(&self.path);
        }
    }
}

pub fn clean_bundle(path: &Path) {
    // Staging directories are separate from the workspace the service created.
    for file in ["config.json", "sentry.pid"] {
        let _ = fs::remove_file(path.join(file));
    }
    let _ = fs::remove_dir_all(path.join("workspace"));
    let _ = fs::remove_dir(path);
}

pub fn runtime_error(error: std::io::Error) -> Error {
    tracing::error!(%error, "sandbox host operation failed");
    drop(error);
    Error::Unavailable
}

#[derive(PartialEq, Eq)]
struct Stamp {
    size: u64,
    inode: u64,
    modified: (i64, u64),
    changed: (i64, u64),
}

#[derive(Default)]
pub struct Snapshot {
    entries: BTreeMap<String, Stamp>,
    scanned: usize,
    truncated: bool,
}

impl Snapshot {
    pub fn read(dir: &OwnedFd) -> Self {
        let mut snapshot = Self::default();
        snapshot.walk(dir, "", 0);
        snapshot
    }

    fn walk(&mut self, dir: &OwnedFd, prefix: &str, depth: usize) {
        let Ok(listing) = Dir::read_from(dir) else {
            self.truncated = true;
            return;
        };
        for item in listing {
            let Ok(item) = item else {
                self.truncated = true;
                break;
            };
            let raw = item.file_name().to_bytes();
            if raw == b"." || raw == b".." {
                continue;
            }
            if self.scanned == MAX_ENTRIES {
                self.truncated = true;
                break;
            }
            self.scanned += 1;
            let Ok(name) = std::str::from_utf8(raw) else {
                self.truncated = true;
                continue;
            };
            if name.contains('\\') || name.chars().any(char::is_control) {
                self.truncated = true;
                continue;
            }
            let shown = format!("{prefix}{name}");
            match item.file_type() {
                FileType::RegularFile => {
                    if let Ok(fd) = openat2(
                        dir,
                        item.file_name(),
                        OFlags::PATH | OFlags::CLOEXEC,
                        Mode::empty(),
                        beneath(),
                    ) && let Ok(stat) = fstat(fd)
                        && FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
                    {
                        self.entries.insert(
                            shown,
                            Stamp {
                                size: stat.st_size.cast_unsigned(),
                                inode: stat.st_ino,
                                modified: (stat.st_mtime, stat.st_mtime_nsec),
                                changed: (stat.st_ctime, stat.st_ctime_nsec),
                            },
                        );
                    } else {
                        self.truncated = true;
                    }
                }
                FileType::Directory if depth < MAX_DEPTH => {
                    if let Ok(sub) = openat2(
                        dir,
                        item.file_name(),
                        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY,
                        Mode::empty(),
                        beneath(),
                    ) {
                        self.walk(&sub, &format!("{shown}/"), depth + 1);
                    } else {
                        self.truncated = true;
                    }
                }
                FileType::Directory | FileType::Unknown => self.truncated = true,
                _ => {}
            }
        }
    }

    pub fn changes(&self, after: Self) -> (Vec<FileChange>, bool) {
        let mut files = Vec::new();
        let mut path_bytes = 0;
        let mut truncated = self.truncated || after.truncated;
        for (path, stamp) in after.entries {
            if self.entries.get(&path) == Some(&stamp) {
                continue;
            }
            path_bytes += path.len();
            if files.len() == MAX_FILES || path_bytes > MAX_PATH_BYTES {
                truncated = true;
                break;
            }
            files.push(FileChange {
                path,
                size: stamp.size,
            });
        }
        (files, truncated)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_beneath_real_directories_are_opened() {
        let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(temp.join("data/dir")).unwrap();
        fs::create_dir_all(temp.join("outside")).unwrap();
        symlink(temp.join("outside"), temp.join("data/link")).unwrap();
        symlink("dir", temp.join("data/internal-link")).unwrap();
        let root = directory(&temp.join("data")).unwrap();
        for name in ["../outside", "/etc", "link", "internal-link"] {
            assert!(resolve(&root, name).is_err(), "{name}");
        }
        assert!(resolve(&root, "dir").is_ok());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn scan_only_reports_new_or_changed_regular_files() {
        let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(temp.join("sub")).unwrap();
        fs::write(temp.join("same"), "same").unwrap();
        fs::write(temp.join("changed"), "was").unwrap();
        let dir = directory(&temp).unwrap();
        let before = Snapshot::read(&dir);
        fs::write(temp.join("changed"), "now longer").unwrap();
        fs::write(temp.join("sub/new"), "new").unwrap();
        symlink("/etc/passwd", temp.join("leak")).unwrap();
        let (files, truncated) = before.changes(Snapshot::read(&dir));
        assert!(!truncated);
        assert_eq!(
            files,
            [
                FileChange {
                    path: "changed".into(),
                    size: 10
                },
                FileChange {
                    path: "sub/new".into(),
                    size: 3
                }
            ]
        );
        fs::remove_dir_all(temp).unwrap();
    }
}
