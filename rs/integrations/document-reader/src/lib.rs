//! The Loamz document reader over HTTP (`services/reader/`: built-in PDF and Office reading, OCR): `POST /v1/extract` and `/v1/render`.

use std::{path::PathBuf, time::Duration};

use async_trait::async_trait;
use base64::Engine as _;
use clap::Args;
use loamz_agents_integration::settings::{SettingsError, secret, text};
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

#[derive(Args, Default)]
#[command(next_help_heading = "Document reader")]
#[group(id = "document-reader")] // Two add-ons may not share one: it would be `Settings` for all
#[allow(clippy::struct_field_names)] // The fields are the names of the flags
pub struct Settings {
    /// The document reader service; without it knowledge imports read only text and Markdown.
    #[arg(long, env = "LOAMZ_AGENTS_READER_URL")]
    reader_url: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_READER_TOKEN", hide_env_values = true)]
    reader_token: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_READER_TOKEN_FILE")]
    reader_token_file: Option<PathBuf>,
}

impl Settings {
    /// Nothing when the operator named no service.
    pub fn document_reader(&self) -> Result<Option<HttpReader>, SettingsError> {
        let Some(url) = text(self.reader_url.as_ref()) else {
            return Ok(None);
        };
        let token = secret(self.reader_token.as_ref(), self.reader_token_file.as_ref())?;
        Ok(Some(HttpReader::new(url, token)))
    }
}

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

    async fn post(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<reqwest::Response, ReadError> {
        let mut request = self
            .http
            .post(format!("{}{path}", self.url))
            .timeout(DEADLINE)
            .json(body);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        request.send().await.map_err(|_| reader_unavailable())
    }
}

fn reader_unavailable() -> ReadError {
    ReadError::Unavailable("the document reader is not reachable".into())
}

#[derive(Deserialize)]
struct Refused {
    detail: String,
}

#[async_trait]
impl DocumentReader for HttpReader {
    fn reads(&self, name: &str) -> bool {
        let kind = extension(name);
        KINDS.iter().chain(&MORE_KINDS).any(|k| *k == kind)
    }

    async fn read(&self, name: &str, bytes: Vec<u8>) -> Result<Text, ReadError> {
        let file = name.rsplit('/').next().unwrap_or(name);
        let body = json!({
            "content_base64": base64::engine::general_purpose::STANDARD.encode(&bytes),
            "filename": file,
            "content_type": "",
            "strategy": "auto",
        });
        let response = self.post("/v1/extract", &body).await?;
        match response.status().as_u16() {
            200 => {}
            413 => {
                return Err(ReadError::Unreadable(
                    "the file is too large to read".into(),
                ));
            }
            _ => return Err(reader_unavailable()),
        }
        let read: Extraction = response.json().await.map_err(|_| reader_unavailable())?;
        read.into_text()
    }

    async fn render_page(
        &self,
        name: &str,
        bytes: Vec<u8>,
        page: u32,
    ) -> Result<Vec<u8>, ReadError> {
        if extension(name) != "pdf" {
            return Err(ReadError::Unreadable(
                "only pages of a PDF can be shown".into(),
            ));
        }
        let body = json!({
            "content_base64": base64::engine::general_purpose::STANDARD.encode(&bytes),
            "page": page,
        });
        let response = self.post("/v1/render", &body).await?;
        match response.status().as_u16() {
            200 => Ok(response
                .bytes()
                .await
                .map_err(|_| reader_unavailable())?
                .to_vec()),
            413 => Err(ReadError::Unreadable(
                "the file is too large to read".into(),
            )),
            422 => Err(ReadError::Unreadable(
                response
                    .json::<Refused>()
                    .await
                    .map_or_else(|_| "the page could not be drawn".into(), |r| r.detail),
            )),
            _ => Err(reader_unavailable()),
        }
    }
}

impl Extraction {
    fn into_text(self) -> Result<Text, ReadError> {
        if !self.success {
            return Err(ReadError::Unreadable(
                self.error
                    .unwrap_or_else(|| "the file could not be read".into()),
            ));
        }
        let unread_pages: Vec<u32> = self
            .pages
            .iter()
            .filter(|page| page.needs_ocr)
            .map(|page| page.page_number)
            .collect();
        // Page markers alone are not text.
        let has_no_text = self
            .markdown
            .lines()
            .all(|line| line.trim().is_empty() || line.trim_start().starts_with("<!--"));
        if has_no_text {
            return Err(ReadError::Unreadable(
                "the file has no text that could be read".into(),
            ));
        }
        Ok(Text {
            text: self.markdown,
            unread_pages,
        })
    }
}
