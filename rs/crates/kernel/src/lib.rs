//! The agent loop and the contracts it runs against: what a conversation is made of, the model it asks, the tools it may use, and the
//! events a run tells. Pure: no database, no web, no vendor.

pub mod address;
pub mod model;
pub mod run;
pub mod tool;
pub mod voice;
pub mod web;

pub use address::{Actor, AddressError, Topic};
pub use model::{
    Attachment, Message, Model, ModelError, ModelEvent, ModelRequest, Role, ToolCall, Usage,
};
pub use run::{Limits, RunEvent, run};
pub use tool::{Tool, ToolError, ToolOutput, ToolSpec};
pub use voice::{Chunks, FORMATS, Hints, Realtime, Say, Speech, Voice, VoiceError};
