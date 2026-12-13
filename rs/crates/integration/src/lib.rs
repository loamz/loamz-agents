//! What the core knows about anything that can be added to it. Start at [`ConnectionKind`].
//!
//! - An add-on implements the traits here and is put into the [`Registry`] when the server starts.
//! - The core asks the registry. It never names an add-on, and it runs with an empty registry.
//! - A workspace's connection reaches an add-on only as a [`Link`], which is read again at every use.

mod connection;
mod error;
mod events;
mod files;
mod registry;
mod results;
pub mod settings;

pub use connection::{
    About, ActingAs, ConnectionKind, Link, NewAddress, OpenLink, Part, TurnConnection,
};
pub use error::{Error, Result};
pub use events::{Event, EventPage, EventSource};
pub use files::{FileAccess, FileEntry, Files, clean_path};
pub use registry::Registry;
pub use results::{GovernedFile, ResultFiles};
