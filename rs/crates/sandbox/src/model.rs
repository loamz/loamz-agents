use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub(crate) const MAX_CODE: usize = 256 << 10;
pub(crate) const MAX_TIMEOUT_MS: u64 = 120_000;
#[cfg(feature = "service")]
pub(crate) const BODY_LIMIT: usize = 2 << 20;

#[derive(Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenSession {
    #[schema(min_length = 1, max_length = 64, pattern = "^[A-Za-z0-9_-]{1,64}$")]
    pub id: String,
    #[schema(max_items = 9)]
    pub mounts: Vec<Mount>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Mount {
    /// /workspace or a named read-only directory directly under /inputs.
    pub target: String,
    /// A directory relative to the sandbox service's data root.
    pub source: String,
    pub read_only: bool,
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
pub struct Session {
    pub id: String,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExecRequest {
    /// Python source, at most 256 KiB in UTF-8.
    pub code: String,
    #[schema(minimum = 1, maximum = 120_000)]
    pub timeout_ms: u64,
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
pub struct ExecResult {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub files: Vec<FileChange>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
pub struct FileChange {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
pub struct Health {
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the request is invalid")]
    Invalid,
    #[error("the sandbox service token is required")]
    Unauthorized,
    #[error("the session was not found")]
    NotFound,
    #[error("the session is busy or the id is in use with different mounts")]
    Conflict,
    #[error("the session stopped and must be closed before reopening")]
    Gone,
    #[error("the HTTP method is not allowed")]
    Method,
    #[error("the request exceeds the size limit")]
    TooLarge,
    #[error("the session limit was reached")]
    AtCapacity,
    #[error("the sandbox runtime is unavailable")]
    Unavailable,
    #[error("the code exceeded its time limit and the session was stopped")]
    Timeout,
}

impl OpenSession {
    pub(crate) fn validate(&mut self) -> Result<(), Error> {
        if !plain_id(&self.id) || self.mounts.len() > 9 {
            return Err(Error::Invalid);
        }
        self.mounts.sort_unstable_by(|a, b| a.target.cmp(&b.target));
        for mount in &self.mounts {
            let allowed = mount.target == "/workspace"
                || (mount.read_only && mount.target.strip_prefix("/inputs/").is_some_and(plain_id));
            if !allowed
                || mount.source.len() > 4096
                || mount.source.split('/').any(|part| {
                    part.is_empty() || part == "." || part == ".." || part.contains('\0')
                })
            {
                return Err(Error::Invalid);
            }
        }
        if self
            .mounts
            .windows(2)
            .any(|pair| pair[0].target == pair[1].target)
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

pub(crate) fn plain_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

impl ExecRequest {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.code.len() > MAX_CODE {
            return Err(Error::TooLarge);
        }
        if !(1..=MAX_TIMEOUT_MS).contains(&self.timeout_ms) {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}
