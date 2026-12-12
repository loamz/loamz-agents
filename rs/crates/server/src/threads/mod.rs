//! Conversations: make a thread, read it, and send a message (the answer streams back as server-sent events).

mod api;
mod attach;
mod run;
mod service;
mod view;

pub use api::{Doc, routes};
