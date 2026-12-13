//! Every direct dependency has an entry in `DEPENDENCIES.toml` that says who stands behind it and why we need it (the rule is in that file).

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::cargo::{Error, Metadata, Result, metadata, read, workspace};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Entry {
    backed_by: String,
    why: String,
}

impl Entry {
    fn is_complete(&self) -> bool {
        !self.backed_by.trim().is_empty() && !self.why.trim().is_empty()
    }
}

type Entries = BTreeMap<String, Entry>;

pub fn run() -> Result<()> {
    let metadata = metadata(&["--no-deps"])?;
    let dependencies = direct_dependencies(&metadata);
    let entries: Entries = toml::from_str(&read(&workspace().join("DEPENDENCIES.toml"))?)?;

    let problems = disagreements(&dependencies, &entries);
    for problem in &problems {
        println!("{problem}");
    }
    println!(
        "{} direct dependencies, {} entries",
        dependencies.len(),
        entries.len()
    );
    if problems.is_empty() {
        Ok(())
    } else {
        Err(Error::DependenciesDisagree)
    }
}

fn direct_dependencies(metadata: &Metadata) -> BTreeSet<&str> {
    let workspace_packages: BTreeSet<&str> = metadata
        .packages
        .iter()
        .map(|package| package.name.as_str())
        .collect();
    metadata
        .packages
        .iter()
        .flat_map(|package| &package.dependencies)
        .map(|dependency| dependency.name.as_str())
        .filter(|name| !workspace_packages.contains(name))
        .collect()
}

fn disagreements(dependencies: &BTreeSet<&str>, entries: &Entries) -> Vec<String> {
    let missing = dependencies
        .iter()
        .filter(|name| !entries.contains_key(**name))
        .map(|name| {
            format!("no entry: {name}  (add it to rs/DEPENDENCIES.toml: who backs it, and why we need it)")
        });
    let incomplete = entries
        .iter()
        .filter(|(_, entry)| !entry.is_complete())
        .map(|(name, _)| format!("incomplete entry: {name}"));
    let stale = entries
        .keys()
        .filter(|name| !dependencies.contains(name.as_str()))
        .map(|name| format!("not used any more: {name}  (remove its entry)"));
    missing.chain(incomplete).chain(stale).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_missing_incomplete_and_stale() {
        let used = BTreeSet::from(["axum", "tokio"]);
        let entry = |backed_by: &str, why: &str| Entry {
            backed_by: backed_by.into(),
            why: why.into(),
        };
        let mut entries = Entries::from([
            ("axum".into(), entry("tokio-rs", " ")),
            ("rand".into(), entry("rust-random", "ids")),
        ]);

        let found = disagreements(&used, &entries);
        assert_eq!(found.len(), 3);
        assert!(found[0].starts_with("no entry: tokio"));
        assert_eq!(found[1], "incomplete entry: axum");
        assert!(found[2].starts_with("not used any more: rand"));

        entries.remove("rand");
        entries.insert("axum".into(), entry("tokio-rs", "the HTTP server"));
        entries.insert("tokio".into(), entry("tokio-rs", "the runtime"));
        assert!(disagreements(&used, &entries).is_empty());
    }
}
