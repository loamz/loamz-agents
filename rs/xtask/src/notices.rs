//! The licence texts of every library compiled into the server, to ship beside the binary.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::cargo::{Error, Package, Result, metadata, output_of, read};

const PROGRAM: &str = "loamz-agents";
const SHIPPED_FEATURES: &str = "postgres,add-ons"; // As in the Dockerfile
const LICENCE_FILES: [&str; 3] = ["LICEN", "COPYING", "NOTICE"]; // How their names start

type NameAndVersion = (String, String);

fn packages_by_version() -> Result<BTreeMap<NameAndVersion, Package>> {
    let metadata = metadata(&[])?;
    let packages = metadata
        .packages
        .into_iter()
        .map(|package| ((package.name.clone(), package.version.clone()), package))
        .collect();

    Ok(packages)
}

pub fn run() -> Result<()> {
    let packages = packages_by_version()?;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "Third-party libraries compiled into the Loamz Agents server."
    )?;
    for library in shipped_dependencies()? {
        let package = packages
            .get(&library)
            .ok_or_else(|| Error::UnknownPackage(library.0.clone()))?;
        if package.source.is_some() {
            write_notice(&mut out, package)?;
        }
    }
    Ok(())
}

/// What the shipped program is built from, without what only its tests or its build need.
fn shipped_dependencies() -> Result<BTreeSet<NameAndVersion>> {
    let tree = output_of(&[
        "tree",
        "--locked",
        "--package",
        PROGRAM,
        "--no-default-features",
        "--features",
        SHIPPED_FEATURES,
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ])?;
    Ok(tree.lines().filter_map(name_and_version).collect())
}

/// Reads a line such as `axum v0.8.9` or `sqlx-macros v0.9.1 (proc-macro)`.
fn name_and_version(line: &str) -> Option<NameAndVersion> {
    let mut words = line.split_whitespace();
    let name = words.next()?;
    let version = words.next()?;
    let version = version.strip_prefix('v').unwrap_or(version);
    Some((name.to_owned(), version.to_owned()))
}

fn write_notice(out: &mut impl Write, package: &Package) -> Result<()> {
    let licence = package.license.as_deref().unwrap_or("see the repository");
    let repository = package.repository.as_deref().unwrap_or_default();
    writeln!(
        out,
        "\n{}\n{} {} ({licence})\n{repository}",
        "=".repeat(80),
        package.name,
        package.version
    )?;

    let files = licence_files(package)?;
    for file in &files {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        writeln!(out, "\n--- {name}\n{}", read(file)?.trim())?;
    }
    if files.is_empty() {
        let authors = package.authors.join(", ");
        let authors = if authors.is_empty() {
            "see the repository"
        } else {
            &authors
        };
        writeln!(out, "Authors: {authors}")?;
    }
    Ok(())
}

fn licence_files(package: &Package) -> Result<Vec<PathBuf>> {
    let folder = package.manifest_path.parent().unwrap_or(Path::new("."));
    let unreadable = |reason| Error::File {
        path: folder.to_owned(),
        reason,
    };

    let mut files = Vec::new();
    for entry in folder.read_dir().map_err(unreadable)? {
        let path = entry.map_err(unreadable)?.path();
        if path.is_file() && is_licence(&path) {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn is_licence(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_uppercase();
    LICENCE_FILES.iter().any(|start| name.starts_with(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_lines_of_the_tree() {
        let axum = ("axum".to_owned(), "0.8.9".to_owned());
        assert_eq!(name_and_version("axum v0.8.9"), Some(axum));
        let macros = ("sqlx-macros".to_owned(), "0.9.1".to_owned());
        assert_eq!(
            name_and_version("sqlx-macros v0.9.1 (proc-macro)"),
            Some(macros)
        );
        assert_eq!(name_and_version(""), None);
    }

    #[test]
    fn knows_a_licence_by_its_name() {
        for name in ["LICENSE-MIT", "licence.txt", "COPYING", "NOTICE.md"] {
            assert!(is_licence(Path::new(name)), "{name}");
        }
        assert!(!is_licence(Path::new("README.md")));
    }
}
