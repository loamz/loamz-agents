//! The Loamz document reader over HTTP (`reader/`: PaddleOCR-VL and the built-in PDF and Office reading): `POST /v1/extract`.

use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use loamz_agents_knowledge::{DocumentReader, ReadError, Text, extension};
use serde::Deserialize;
use serde_json::json;

/// A long scanned document takes the layout engine minutes.
const DEADLINE: Duration = Duration::from_mins(10);

/// What the service reads (its README); the rest is refused before the bytes are sent.
const KINDS: [&str; 18] = [
    "pdf", "doc", "docx", "ppt", "pptx", "xls", "xlsx", "odt", "odp", "ods", "rtf", "html", "htm",
    "csv", "tsv", "json", "png", "jpg",
];
const MORE_KINDS: [&str; 3] = ["jpeg", "tif", "tiff"];

pub struct HttpReader {
    http: reqwest::Client,
    url: String,
    token: Option<String>,
}

#[derive(Deserialize)]
struct Extraction {
    success: bool,
    #[serde(default)]
    markdown: String,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    pages: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    page_number: u32,
    #[serde(default)]
    needs_ocr: bool,
}

impl HttpReader {
    /// `url` is the service's root; `token` its bearer token when it asks for one.
    #[must_use]
    pub fn new(url: &str, token: Option<String>) -> Self {
        Self {
            http: reqwest::Client::new(),
            url: url.trim_end_matches('/').to_owned(),
            token,
        }
    }
}

#[async_trait]
impl DocumentReader for HttpReader {
    fn reads(&self, name: &str) -> bool {
        let kind = extension(name);
        KINDS.iter().chain(&MORE_KINDS).any(|k| *k == kind)
    }

    async fn read(&self, name: &str, bytes: Vec<u8>) -> Result<Text, ReadError> {
        let unreachable = || ReadError::Unavailable("the document reader is not reachable".into());
        let file = name.rsplit('/').next().unwrap_or(name);
        let body = json!({
            "content_base64": base64::engine::general_purpose::STANDARD.encode(&bytes),
            "filename": file,
            "content_type": "",
            "strategy": "auto",
        });
        let mut request = self
            .http
            .post(format!("{}/v1/extract", self.url))
            .timeout(DEADLINE)
            .json(&body);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await.map_err(|_| unreachable())?;
        match response.status().as_u16() {
            200 => {}
            413 => {
                return Err(ReadError::Unreadable(
                    "the file is too large to read".into(),
                ));
            }
            _ => return Err(unreachable()),
        }
        let read: Extraction = response.json().await.map_err(|_| unreachable())?;
        if !read.success {
            return Err(ReadError::Unreadable(
                read.error
                    .unwrap_or_else(|| "the file could not be read".into()),
            ));
        }
        let unread_pages: Vec<u32> = read
            .pages
            .iter()
            .filter(|p| p.needs_ocr)
            .map(|p| p.page_number)
            .collect();
        // Page markers alone are not text.
        let said_nothing = read
            .markdown
            .lines()
            .all(|l| l.trim().is_empty() || l.trim_start().starts_with("<!--"));
        if said_nothing {
            return Err(ReadError::Unreadable(
                "the file has no text that could be read".into(),
            ));
        }
        Ok(Text {
            text: read.markdown,
            unread_pages,
        })
    }
}
