//! The agent loop and the contracts it runs against: what a conversation is made of, the model it asks, the tools it may use, and the
//! events a run tells. Pure: no database, no web, no vendor.

mod act;
pub mod address;
mod agent;
mod context;
mod drive;
mod event;
pub mod model;
mod next;
mod own;
pub mod run;
mod session;
pub mod tool;
pub mod voice;
pub mod web;

pub use address::{Actor, AddressError, Topic};
pub use agent::{Agent, AgentLoop, Limits as TurnLimits, Prepare};
pub use event::Event;
pub use model::{
    Attachment, Message, Model, ModelError, ModelEvent, ModelRequest, Original, Role, ToolCall,
    Usage,
};
pub use next::{Next, Todo, Told, next};
pub use own::{WakeMe, WriteNotes};
pub use run::{Limits, RunEvent, run};
pub use session::{
    Answered, Cause, Closed, Conversation, Entry, ExecState, Measured, Operation, Saved, SentFile,
    Session, SessionStore, Standing, Step, Then, Unread,
};
pub use tool::{
    Answer, Approval, Later, Outcome, Recovery, Rules, Tool, ToolError, ToolOutput, ToolSpec,
};
pub use voice::{Chunks, FORMATS, Hints, Realtime, Say, Speech, Voice, VoiceError};
