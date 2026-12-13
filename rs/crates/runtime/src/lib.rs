//! Durable work. A task is a row in the database; this crate decides which server runs it and when, how many run at once, when it
//! has to stop, and who takes over when a server is lost. What a task does is its executor's business: an agent's turn, a step of a
//! workflow and a file of an import are run by the same runtime and know nothing of each other.

mod bell;
mod execution;
mod live;
mod places;
mod schedule;
mod store;
mod supervisor;
mod task;
mod work;

pub use bell::Bell;
pub use live::{Live, Lives, Part, Seen, Watch, saved_id};
pub use places::{Lane, Limits, Places};
pub use schedule::{BadSchedule, Schedule};
pub use store::{Abandoned, Due, LEASE, TaskError, TaskStore};
pub use supervisor::{Runtime, Timing};
pub use task::{Beat, End, Kind, Owned, State, Stopping, Task};
pub use work::{Ended, Executor, Halt, Work};
