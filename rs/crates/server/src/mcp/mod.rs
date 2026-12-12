//! MCP connections and the write-only credentials held for them in `OpenBao`.

mod api;
mod service;
mod tool;
mod vault;

pub use api::{Doc, routes};
pub use service::Mcp;
pub(crate) use service::qualified_name;
pub use vault::{OpenBaoSettings, SecretStore, VaultError};
