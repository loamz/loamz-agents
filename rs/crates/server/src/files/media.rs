//! What is said about a file from its name and size alone.

/// One file that may be written here, shown to a model or read for an import.
pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;

/// The MIME type of a file that a model can be shown as it is: a picture or a PDF.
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
