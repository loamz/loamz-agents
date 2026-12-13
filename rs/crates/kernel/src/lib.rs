//! The agent kernel. Start at `execution/mod.rs` for the turn loop.
//!
//! - [`next()`] chooses an action from open operations and unread input.
//! - The executor runs that action and sends one [`Step`] to [`SessionStore::save`].
//! - The store returns the next action with the committed position.
//!
//! The context sent to the model is a separate view. Losing old messages from
//! that view cannot erase pending approvals or restart a completed tool call.

mod agent;
mod context;
mod decision;
mod event;
mod execution;
pub mod model;
pub mod session;
pub mod tool;
mod topic;
pub mod voice;
pub mod web;

pub use agent::{Agent, AgentLoop, Limits as TurnLimits, Prepare};
pub use decision::{Next, Todo, Told, next};
pub use event::Event;
pub use model::{
    Attachment, Message, Model, ModelError, ModelEvent, ModelRequest, Original, Role, ToolCall,
    Usage,
};
pub use session::{
    Answered, Cause, Closed, Conversation, Entry, ExecState, Measured, Operation, Saved, SentFile,
    Session, SessionStore, Standing, Step, Then, Unread,
};
pub use tool::builtins::{WakeMe, WriteNotes};
pub use tool::{
    AgentRequest, Answer, Approval, Later, Outcome, Recovery, Rules, Tool, ToolError, ToolOutput,
    ToolSpec,
};
pub use topic::{Topic, TopicError};
pub use voice::{Chunks, FORMATS, Hints, Realtime, Say, Speech, Voice, VoiceError};
