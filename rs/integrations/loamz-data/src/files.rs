//! Data's volumes, as files that knowledge can import.

use async_trait::async_trait;
use loamz_agents_integration::{Error, FileAccess, FileEntry, Files, Result, clean_path};
use serde::Deserialize;

use crate::client::{Data, Session};

const MAX_LISTING_BYTES: usize = 4 * 1024 * 1024;

#[derive(Deserialize)]
struct Listing {
    items: Vec<ListedFile>,
}

#[derive(Deserialize)]
struct ListedFile {
    path: String,
    size: u64,
}

impl Data {
    async fn file_session(&self, access: &FileAccess<'_>, volume: &str) -> Result<Session> {
        if !clean_path(volume) || volume.contains('/') {
            return Err(Error::Invalid("name a volume id".into()));
        }
        self.session(access.link, access.acting, access.parts).await
    }
}

#[async_trait]
impl Files for Data {
    async fn list(&self, access: &FileAccess<'_>, volume: &str) -> Result<Vec<FileEntry>> {
        let session = self.file_session(access, volume).await?;
        let url = self.address_of(&session, &["volumes", volume, "files"])?;
        let listing = self.download(&session, url, MAX_LISTING_BYTES).await?;

        let listing: Listing = serde_json::from_slice(&listing)
            .map_err(|_| Error::Unavailable("Loamz Data returned an invalid file list".into()))?;
        let entry = |file: ListedFile| FileEntry {
            path: file.path,
            size: file.size,
        };
        Ok(listing.items.into_iter().map(entry).collect())
    }

    async fn read(
        &self,
        access: &FileAccess<'_>,
        volume: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        let session = self.file_session(access, volume).await?;
        let mut parts = vec!["volumes", volume, "files"];
        parts.extend(path.split('/'));
        let url = self.address_of(&session, &parts)?;
        self.download(&session, url, max_bytes).await
    }

    /// Data says "not found" also when the volume may not be read, by the person or by this application acting for them.
    fn not_found_hint(&self) -> &'static str {
        "the volume was not found, or may not be read: both you and the Loamz Agents application need READ VOLUME on it, with USE CATALOG and USE SCHEMA"
    }
}
