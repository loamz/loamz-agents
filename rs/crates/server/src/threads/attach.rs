//! Files sent with a message: what the model is given of them. Pictures and small PDFs go to the model as they are; of anything
//! else it reads the text, taken once when the message is sent.

use std::sync::Arc;

use loamz_agents_kernel::{Attachment, Message};
use loamz_agents_knowledge::ReadError;
use loamz_agents_stores::MessageFile;

use crate::{
    error::{Error, Result},
    files::{MAX_FILE_BYTES, media_type},
    state::Shared,
};

const MAX_FILES: usize = 8;

/// The files of one message together.
const MAX_BYTES: usize = MAX_FILE_BYTES;

/// A larger PDF is sent as its text: hundreds of pages as pictures would not fit what a model can take in.
const MAX_NATIVE_PDF: usize = 5 * 1024 * 1024;

/// Bytes of pictures and PDFs sent again with a conversation, newest first.
const MAX_HISTORY_BYTES: usize = 30 * 1024 * 1024;

/// Characters of one file's text the model is given.
const MAX_FILE_TEXT: usize = 100_000;

pub(super) async fn bytes(app: &Shared, ws: &str, thread: &str, path: &str) -> Result<Vec<u8>> {
    let files = app
        .platform
        .uploads()
        .ok_or_else(|| Error::Invalid("this server keeps no uploaded files".into()))?;
    let volume = format!("{}{thread}", crate::code::CONVERSATION_PREFIX);
    let (ws, path) = (ws.to_owned(), path.to_owned());
    files
        .off(move |f| f.read_now(&ws, &volume, &path, MAX_FILE_BYTES))
        .await
}

fn clip(text: &str) -> String {
    match text.char_indices().nth(MAX_FILE_TEXT) {
        Some((end, _)) => format!("{}\n[the file was cut here]", &text[..end]),
        None => text.to_owned(),
    }
}

/// Whether the bytes are what the name says. A file a model refuses would be sent again with every later message.
pub(super) fn is_what_it_says(media_type: &str, data: &[u8]) -> bool {
    match media_type {
        "image/png" => data.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => data.starts_with(b"\xff\xd8\xff"),
        "image/gif" => data.starts_with(b"GIF8"),
        "image/webp" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
        "application/pdf" => data.starts_with(b"%PDF-"),
        _ => false,
    }
}

/// The text of a file the model cannot take as it is.
async fn text(app: &Shared, path: &str, data: Vec<u8>) -> Result<String> {
    let data = match String::from_utf8(data) {
        Ok(text) if !text.contains('\0') => return Ok(clip(&text)),
        Ok(text) => text.into_bytes(),
        Err(not_text) => not_text.into_bytes(),
    };
    if !app.knowledge.reader.reads(path) {
        return Err(Error::Invalid(format!(
            "{path} is not a kind of file that can be read"
        )));
    }
    match app.knowledge.reader.read(path, data).await {
        Ok(read) => Ok(clip(&read.text)),
        Err(ReadError::Unreadable(why)) => Err(Error::Invalid(format!("{path}: {why}"))),
        Err(ReadError::Unavailable(why)) => Err(Error::Unavailable(why)),
    }
}

/// Checks the files of a new message and reads what has to be read before it is recorded.
pub(super) async fn accept(
    app: &Shared,
    ws: &str,
    thread: &str,
    paths: &[String],
) -> Result<Vec<MessageFile>> {
    if paths.len() > MAX_FILES {
        return Err(Error::Invalid(format!(
            "a message has at most {MAX_FILES} files"
        )));
    }
    let mut total = 0;
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let data = bytes(app, ws, thread, path).await?;
        total += data.len();
        if total > MAX_BYTES {
            return Err(Error::Invalid(format!(
                "the files of a message are at most {} MiB together",
                MAX_BYTES / 1024 / 1024
            )));
        }
        let native = match media_type(path) {
            Some(kind) if !is_what_it_says(kind, &data) => {
                return Err(Error::Invalid(format!(
                    "{path} is not the file its name says"
                )));
            }
            Some("application/pdf") => data.len() <= MAX_NATIVE_PDF,
            Some(_) => true,
            None => false,
        };
        files.push(MessageFile {
            path: path.clone(),
            text: if native {
                None
            } else {
                Some(text(app, path, data).await?)
            },
        });
    }
    Ok(files)
}

/// Gives each message of the history the files that came with it.
pub(super) async fn show(
    app: &Shared,
    ws: &str,
    thread: &str,
    history: &mut [Message],
    sent: &[(usize, Vec<MessageFile>)],
) -> Result<()> {
    let mut left = MAX_HISTORY_BYTES;
    for (index, files) in sent.iter().rev() {
        let Some(message) = history.get_mut(*index) else {
            continue;
        };
        for file in files {
            let path = &file.path;
            let note = if let Some(text) = &file.text {
                format!("[Attached file: {path}]\n{text}")
            } else {
                match bytes(app, ws, thread, path).await {
                    Ok(data) if data.len() <= left => {
                        left -= data.len();
                        message.attachments.push(Attachment {
                            name: path.clone(),
                            media_type: media_type(path).unwrap_or("application/pdf").into(),
                            bytes: Arc::from(data),
                        });
                        format!("[Attached file: {path}]")
                    }
                    Ok(_) => format!("[Attached earlier, not sent again: {path}]"),
                    Err(Error::NotFound) => format!("[Attached file no longer there: {path}]"),
                    Err(error) => return Err(error),
                }
            };
            if !message.text.is_empty() {
                message.text.push_str("\n\n");
            }
            message.text.push_str(&note);
        }
    }
    Ok(())
}
