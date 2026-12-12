//! What a task is, and how it ends.

/// What kind of work a task is: which executor runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A turn of an agent.
    Agent,
    /// A step of a workflow run.
    Step,
    /// A file of an import.
    Import,
}

impl Kind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Step => "step",
            Self::Import => "import",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Agent, Self::Step, Self::Import]
            .into_iter()
            .find(|k| k.as_str() == text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Queued,
    Running,
    Done,
    /// Ended for now: an approval or an answer will queue the next one.
    Waiting,
    Failed,
    /// Ended because a person said so.
    Stopped,
}

impl State {
    const ALL: [Self; 6] = [
        Self::Queued,
        Self::Running,
        Self::Done,
        Self::Waiting,
        Self::Failed,
        Self::Stopped,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Waiting => "waiting",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == text)
    }

    /// Whether nothing more happens to the task.
    #[must_use]
    pub const fn is_over(self) -> bool {
        !matches!(self, Self::Queued | Self::Running)
    }
}

/// The proof that a server holds a task now. A task that was taken over has a higher generation, so what its former owner still
/// wants to save is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owned {
    pub id: String,
    pub generation: i64,
}

/// A task as the server that took it sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub owned: Owned,
    pub workspace: String,
    pub kind: Kind,
    /// What it works on: a session, a step of a run, a file of an import.
    pub subject: String,
    /// Whose sign-in it needs; empty when it acts as a service.
    pub person: String,
    /// What was decided when the work was accepted (versions, model, limits), as JSON its executor understands.
    pub pinned: String,
    /// How many servers in a row were lost while they held it.
    pub lost: i64,
}

/// How a task ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    Waiting,
    /// The reason is shown to people.
    Failed(String),
}

impl End {
    #[must_use]
    pub const fn state(&self) -> State {
        match self {
            Self::Done => State::Done,
            Self::Waiting => State::Waiting,
            Self::Failed(_) => State::Failed,
        }
    }

    #[must_use]
    pub fn reason(&self) -> &str {
        match self {
            Self::Done | Self::Waiting => "",
            Self::Failed(why) => why,
        }
    }
}

/// What became of a wish to stop a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopping {
    /// It is running; it ends at its next saved step.
    Asked,
    /// It had not started, and now never will.
    Stopped,
    /// It was already over.
    Over,
    /// There is no such task in the workspace.
    Unknown,
}

/// A task this server still holds, as the database says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beat {
    pub owned: Owned,
    /// A person asked for it to stop.
    pub stop: bool,
}
