//! The model vendors. Each is a `Model` of the kernel; nothing else in the server names one.

pub mod openai;

pub use openai::OpenAi;
