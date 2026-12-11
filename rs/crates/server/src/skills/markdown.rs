//! Reading a skill: its front matter and Markdown.

//! Workspace skill catalog and the tool for an agent's pinned skill versions.

use serde::Deserialize;

use crate::error::{Error, Result};

pub(crate) fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

pub(crate) fn parse(markdown: &str) -> Result<FrontMatter> {
    let invalid = || {
        Error::Invalid(
            "supply a SKILL.md with YAML name, description and a Markdown body, at most 32 KiB"
                .into(),
        )
    };
    if markdown.len() > MAX_SKILL || markdown.contains('\0') {
        return Err(invalid());
    }
    let mut lines = markdown.split_inclusive('\n');
    if lines.next().map(str::trim_end) != Some("---") {
        return Err(invalid());
    }
    let mut header = String::new();
    for line in lines.by_ref() {
        if line.trim_end() == "---" {
            let metadata: FrontMatter = yaml_serde::from_str(&header).map_err(|_| invalid())?;
            if !valid_name(&metadata.name)
                || metadata.description.trim().is_empty()
                || metadata.description.chars().count() > 500
                || metadata.description.chars().any(char::is_control)
                || !lines.any(|line| !line.trim().is_empty())
            {
                return Err(invalid());
            }
            return Ok(metadata);
        }
        if header.len() + line.len() > 4096 {
            return Err(invalid());
        }
        header.push_str(line);
    }
    Err(invalid())
}

pub(crate) const MAX_SKILL: usize = 32 << 10;

#[derive(Deserialize)]
pub(crate) struct FrontMatter {
    pub(super) name: String,
    pub(super) description: String,
}
