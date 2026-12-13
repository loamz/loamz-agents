//! Files of an outside system that knowledge can import. A volume is a named folder there.

use async_trait::async_trait;

use crate::{ActingAs, Link, Result};

const MAX_PATH_BYTES: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String, // From the volume's root, with `/` between parts
    pub size: u64,
}

/// Who looks at the files of which connection.
pub struct FileAccess<'a> {
    pub link: &'a dyn Link,
    pub acting: &'a ActingAs,
    pub parts: Option<&'a [String]>, // For an agent, what it was given; for a person, everything they may see
}

#[async_trait]
pub trait Files: Send + Sync {
    /// The files of a volume. `NotFound` when there is none of that name, or the one who looks may not see it.
    async fn list(&self, access: &FileAccess<'_>, volume: &str) -> Result<Vec<FileEntry>>;

    /// A file's content, at most `max_bytes`.
    async fn read(
        &self,
        access: &FileAccess<'_>,
        volume: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>>;

    /// What to tell a person whose volume was not found.
    fn not_found_hint(&self) -> &'static str {
        "the volume was not found, or you may not read it"
    }
}

/// Whether a path inside a volume is made of plain names, so that it cannot climb out.
#[must_use]
pub fn clean_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_PATH_BYTES
        && path.split('/').all(|part| {
            !part.is_empty()
                && !matches!(part, "." | "..")
                && !part.contains('\\')
                && !part.chars().any(char::is_control)
        })
}
