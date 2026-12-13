//! Large results that go to the agent's Python as a file instead of through the model.

use async_trait::async_trait;
use loamz_agents_kernel::ToolError;

/// A result that somebody else decides about: whether it may be seen is asked again before and after Python has run on it.
#[async_trait]
pub trait GovernedFile: Send + Sync {
    /// The end of the file's name, such as `arrow`.
    fn extension(&self) -> &'static str;

    /// How much will be read. It is counted before the content is fetched.
    fn size(&self) -> usize;

    async fn content(&self) -> Result<Vec<u8>, ToolError>;

    async fn check_access(&self) -> Result<(), ToolError>;
}

/// Where a turn leaves files for Python.
#[async_trait]
pub trait ResultFiles: Send + Sync {
    /// Counts what goes to the model or to Python against what one turn may bring in.
    async fn charge(&self, bytes: usize) -> Result<(), ToolError>;

    /// Saves the file and returns the path Python opens it at.
    async fn deliver(&self, file: Box<dyn GovernedFile>) -> Result<String, ToolError>;
}
