//! A workspace's files, as one contract (`Files`: list and read a volume), and the API for uploading where the server keeps them
//! itself. A "volume" is a named folder. Who implements the contract is the platform's choice.

mod api;
mod contract;

pub use api::{Doc, routes};
pub use contract::{Access, FileEntry, Files, MAX_FILE_BYTES, clean_path, media_type};
