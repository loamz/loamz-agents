//! How a setting is read, the same for the core and for every add-on. An empty value counts as not set.
//!
//! A secret is `NAME`, or the content of the file `NAME_FILE` points at: a mounted file does not show in the process's environment or in
//! `docker inspect`.

use std::path::{Path, PathBuf};

/// Why a setting cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("{name} is not set ({hint})")]
    Missing {
        name: &'static str,
        hint: &'static str,
    },
    #[error("{name}: {reason}")]
    Invalid { name: &'static str, reason: String },
    #[error("{}: {source}", file.display())]
    Unreadable {
        file: PathBuf,
        source: std::io::Error,
    },
    #[error("{} is empty", .0.display())]
    Empty(PathBuf),
}

#[must_use]
pub fn text(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|v| !v.is_empty())
}

#[must_use]
pub fn path(value: Option<&PathBuf>) -> Option<&Path> {
    value
        .map(PathBuf::as_path)
        .filter(|p| !p.as_os_str().is_empty())
}

/// A comma separated list.
#[must_use]
pub fn list(value: Option<&String>) -> Vec<String> {
    text(value)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn required<'a>(
    value: Option<&'a String>,
    name: &'static str,
    hint: &'static str,
) -> Result<&'a str, SettingsError> {
    text(value).ok_or(SettingsError::Missing { name, hint })
}

/// A secret given directly, or else the content of a file.
pub fn secret(
    value: Option<&String>,
    from_file: Option<&PathBuf>,
) -> Result<Option<String>, SettingsError> {
    if let Some(value) = text(value) {
        return Ok(Some(value.to_owned()));
    }
    let Some(file) = path(from_file) else {
        return Ok(None);
    };

    let content = std::fs::read_to_string(file).map_err(|source| SettingsError::Unreadable {
        file: file.to_owned(),
        source,
    })?;
    let content = content.trim();
    if content.is_empty() {
        return Err(SettingsError::Empty(file.to_owned()));
    }
    Ok(Some(content.to_owned()))
}
