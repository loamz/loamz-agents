//! What starts work again and again, for always-on agents and workflows alike: a schedule (agents only) or a topic. An agent's
//! triggers are changed by its owner and the admins, a workflow's by the person who made it.

mod api;
mod service;
pub use api::{Doc, routes};
