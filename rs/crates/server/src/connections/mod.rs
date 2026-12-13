//! A workspace's connections to outside systems: the one door through which agents, knowledge and events reach them. What kinds there are
//! is up to the add-ons this server was started with; nothing here knows one by name.
//!
//! - [`WorkspaceConnections`] finds connections and opens them.
//! - `service` holds who may add, change and remove one.
//! - `tools` is what agents get from them.
//! - `vault` keeps their secrets.

mod api;
mod link;
mod registry;
mod service;
mod tools;
mod vault;
mod views;

pub use api::{Doc, routes};

pub(crate) use registry::LinkedConnection;
pub use registry::WorkspaceConnections;
pub(crate) use tools::TurnConnections;
pub use vault::{OpenBaoSettings, SecretStore, VaultError, open_vault};
