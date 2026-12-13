//! Why an outside system did not do what it was asked.

use loamz_agents_kernel::ToolError;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("not found")]
    NotFound, // Also when whoever asks may not see it: the two are never told apart
    #[error("{0}")]
    Invalid(String), // The words are for the person who gave it
    #[error("sign in again")]
    SignedOut,
    #[error("{0}")]
    Unavailable(String), // Another try may work
}

pub type Result<T> = std::result::Result<T, Error>;

/// Inside a tool, the model is told why.
impl From<Error> for ToolError {
    fn from(error: Error) -> Self {
        Self::Failed(error.to_string())
    }
}
