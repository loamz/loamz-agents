//! What a workspace's files are, whoever keeps them: a volume of named files that can be listed and read.

//! A workspace's files, as one contract (`Files`: list and read a volume), and the API for uploading where the server keeps them
//! itself. A "volume" is a named folder. Who implements the contract is the platform's choice.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::error::Result;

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

/// The MIME type of a file a model can be shown as it is: a picture or a PDF, told by its name.
#[must_use]
pub fn media_type(path: &str) -> Option<&'static str> {
    Some(match loamz_agents_knowledge::extension(path).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "pdf" => "application/pdf",
        _ => return None,
    })
}
