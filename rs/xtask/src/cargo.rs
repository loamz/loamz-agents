//! What cargo knows about this workspace.

use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {reason}")]
    File { path: PathBuf, reason: io::Error },
    #[error("cargo {command} failed")]
    Cargo { command: String },
    #[error("cargo metadata could not be read: {0}")]
    Metadata(#[from] serde_json::Error),
    #[error("DEPENDENCIES.toml could not be read: {0}")]
    Entries(#[from] toml::de::Error),
    #[error("{0}")]
    Output(#[from] io::Error),
    #[error("{0} is in the build and not in cargo's metadata")]
    UnknownPackage(String),
    #[error("the dependencies and DEPENDENCIES.toml do not agree")]
    DependenciesDisagree,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Deserialize)]
pub struct Metadata {
    pub packages: Vec<Package>,
}

#[derive(Deserialize)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub source: Option<String>, // None for the crates of this repository
    pub license: Option<String>,
    pub repository: Option<String>,
    pub authors: Vec<String>,
    pub manifest_path: PathBuf,
    pub dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
pub struct Dependency {
    pub name: String,
}

/// The folder of the workspace, whatever folder the task is started from.
pub fn workspace() -> &'static Path {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().unwrap_or(manifest_dir)
}

/// The output of a cargo command. Its own messages go to the terminal.
pub fn output_of(arguments: &[&str]) -> Result<String> {
    let output = Command::new("cargo")
        .args(arguments)
        .current_dir(workspace())
        .stderr(Stdio::inherit())
        .output()?;
    if !output.status.success() {
        let command = arguments.join(" ");
        return Err(Error::Cargo { command });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `more` narrows what is asked for, such as `--no-deps`.
pub fn metadata(options: &[&str]) -> Result<Metadata> {
    let arguments = ["metadata", "--format-version", "1", "--locked"];
    let output = output_of(&[&arguments, options].concat())?;
    Ok(serde_json::from_str(&output)?)
}

/// The text of a file, with the line ends of this system. A letter that is not UTF-8, as in some licences, is no reason to stop.
pub fn read(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|reason| Error::File {
        path: path.to_owned(),
        reason,
    })?;
    Ok(String::from_utf8_lossy(&bytes).replace("\r\n", "\n"))
}
