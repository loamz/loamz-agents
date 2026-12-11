//! The skills that come with the server.

//! Workspace skill catalog and the tool for an agent's pinned skill versions.

use loamz_agents_stores::SkillRef;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

use super::api::SkillSummary;
use super::markdown::{FrontMatter, parse};

pub(crate) const BUILTINS: [&str; 6] = [
    include_str!("../../skills/api-testing.md"),
    include_str!("../../skills/code-review.md"),
    include_str!("../../skills/data-analysis.md"),
    include_str!("../../skills/debugging.md"),
    include_str!("../../skills/project-planning.md"),
    include_str!("../../skills/web-research.md"),
];

pub(crate) struct Builtin {
    pub(super) metadata: FrontMatter,
    pub(super) id: String,
    pub(super) markdown: &'static str,
}

pub(crate) fn builtins() -> &'static [Builtin] {
    static CATALOG: OnceLock<Vec<Builtin>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        BUILTINS
            .into_iter()
            .filter_map(|markdown| {
                let metadata = parse(markdown).ok()?;
                Some(Builtin {
                    metadata,
                    id: format!("builtin:{:x}", Sha256::digest(markdown.as_bytes())),
                    markdown,
                })
            })
            .collect()
    })
}

impl Builtin {
    pub(super) fn reference(&self) -> SkillRef {
        SkillRef {
            id: self.id.clone(),
            name: self.metadata.name.clone(),
            version: 1,
        }
    }

    pub(super) fn info(&self) -> SkillSummary {
        SkillSummary {
            name: self.metadata.name.clone(),
            description: self.metadata.description.clone(),
            version: 1,
            published_version: 1,
            mine: false,
            builtin: true,
        }
    }
}

pub(crate) fn builtin(name: &str) -> Option<&'static Builtin> {
    builtins().iter().find(|skill| skill.metadata.name == name)
}
