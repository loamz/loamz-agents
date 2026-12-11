//! Data's volumes as the files knowledge imports.

use async_trait::async_trait;
use serde::Deserialize;

use super::Data;
use crate::{
    error::{Error, Result},
    files::{Access, FileEntry, Files, clean_path},
};

/// A listing from Data.
const MAX_LISTING_BYTES: usize = 4 * 1024 * 1024;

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
