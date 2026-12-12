//! Documents to text, as one contract with an adapter per engine: plain text is read here; everything else (PDF, scans, Office, images)
//! by a document reader service (PaddleOCR-VL), and a stronger one can take its place without the rest knowing.

use std::{path::Path, sync::Arc};

use async_trait::async_trait;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ReadError {
    /// This file cannot be turned into text; the words may be told to the person who gave it.
    #[error("{0}")]
    Unreadable(String),
    /// The reader could not be asked: another try may work.
    #[error("{0}")]
    Unavailable(String),
}

/// What was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    /// Pages that have something on them which could not be read (a scan, with no engine that reads scans).
    pub unread_pages: Vec<u32>,
}

#[async_trait]
pub trait DocumentReader: Send + Sync {
    /// Whether it reads files named like this.
    fn reads(&self, name: &str) -> bool;

    async fn read(&self, name: &str, bytes: Vec<u8>) -> Result<Text, ReadError>;

    /// Page `page` (from 1) of the file as a PNG, to show a model the page itself.
    async fn render_page(
        &self,
        _name: &str,
        _bytes: Vec<u8>,
        _page: u32,
    ) -> Result<Vec<u8>, ReadError> {
        Err(ReadError::Unreadable(
            "pages of this file cannot be shown".into(),
        ))
    }
}

/// The file's extension in small letters, without the dot.
#[must_use]
pub fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Text and Markdown: nothing to do but check that it is text.
pub struct PlainText;

#[async_trait]
impl DocumentReader for PlainText {
    fn reads(&self, name: &str) -> bool {
        matches!(extension(name).as_str(), "txt" | "md" | "markdown")
    }

    async fn read(&self, _name: &str, bytes: Vec<u8>) -> Result<Text, ReadError> {
        let text = String::from_utf8(bytes)
            .map_err(|_| ReadError::Unreadable("the file is not UTF-8 text".into()))?;
        Ok(Text {
            text,
            unread_pages: vec![],
        })
    }
}

/// Several readers as one: the first that reads a name reads it.
pub struct Readers(pub Vec<Arc<dyn DocumentReader>>);

#[async_trait]
impl DocumentReader for Readers {
    fn reads(&self, name: &str) -> bool {
        self.0.iter().any(|r| r.reads(name))
    }

    async fn read(&self, name: &str, bytes: Vec<u8>) -> Result<Text, ReadError> {
        match self.0.iter().find(|r| r.reads(name)) {
            Some(reader) => reader.read(name, bytes).await,
            None => Err(ReadError::Unreadable(
                "not a kind of file that is read".into(),
            )),
        }
    }

    async fn render_page(
        &self,
        name: &str,
        bytes: Vec<u8>,
        page: u32,
    ) -> Result<Vec<u8>, ReadError> {
        match self.0.iter().find(|r| r.reads(name)) {
            Some(reader) => reader.render_page(name, bytes, page).await,
            None => Err(ReadError::Unreadable(
                "not a kind of file that is read".into(),
            )),
        }
    }
}
