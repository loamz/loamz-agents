//! Answers to interrupts: the questions an agent asked before it acts. Every open one is answered at once, and an answer sent again counts
//! once.

use loamz_agents_stores::{Answered, ApprovalDecision, DecisionResult, PendingApproval};

use super::{door::Customer, input::ResumeEntry};
use crate::{error::Result, state::Shared};

/// Why a resume is refused, as AG-UI's `RUN_ERROR` code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    /// An interrupt that waits was not answered.
    InterruptOpen,
    /// It was answered before, the other way.
    AlreadyDecided,
    /// No such interrupt in this conversation.
    Unknown,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::InterruptOpen => "interrupt_open",
            Self::AlreadyDecided => "already_decided",
            Self::Unknown => "unknown_interrupt",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::InterruptOpen => "every open interrupt has to be answered in resume",
            Self::AlreadyDecided => "this interrupt was answered before, the other way",
            Self::Unknown => "there is no such interrupt in this thread",
        }
    }
}

/// What answering did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// Something was decided: the agent goes on.
    Decided,
    /// Everything was decided before, the same way: this is the same answer sent again.
    Repeated,
    Refused(Refusal),
}

/// Decides what the entries answer. Nothing is decided unless every entry is in order.
pub(super) async fn answer(
    app: &Shared,
    customer: &Customer,
    session: &str,
    open: &[PendingApproval],
    entries: &[ResumeEntry],
) -> Result<Answer> {
    if open
        .iter()
        .any(|ask| entries.iter().all(|entry| entry.interrupt_id != ask.id))
    {
        return Ok(Answer::Refused(Refusal::InterruptOpen));
    }
    let mut waiting = vec![];
    for entry in entries {
        match settled(app, customer, session, entry).await? {
            Ok(true) => waiting.push(entry),
            Ok(false) => {}
            Err(refusal) => return Ok(Answer::Refused(refusal)),
        }
    }
    if waiting.is_empty() {
        return Ok(Answer::Repeated);
    }
    for entry in waiting {
        let decision = ApprovalDecision {
            by: &customer.owner,
            yes: entry.approves(),
            comment: entry.comment(),
            server: app.runtime.server(),
        };
        match app
            .approvals
            .decide(customer.workspace(), &entry.interrupt_id, &decision)
            .await?
        {
            DecisionResult::Recorded => {}
            DecisionResult::NotFound => return Ok(Answer::Refused(Refusal::Unknown)),
            // Another request with the same answer may have been first.
            DecisionResult::AlreadyDecided => match settled(app, customer, session, entry).await? {
                Ok(_) => {}
                Err(refusal) => return Ok(Answer::Refused(refusal)),
            },
        }
    }
    Ok(Answer::Decided)
}

/// Whether the entry still has to be decided (`true`), was decided the same way already (`false`), or is refused.
async fn settled(
    app: &Shared,
    customer: &Customer,
    session: &str,
    entry: &ResumeEntry,
) -> Result<std::result::Result<bool, Refusal>> {
    let found = app
        .approvals
        .answered(customer.workspace(), &customer.owner, &entry.interrupt_id)
        .await?;
    Ok(match found {
        Some((_, asked_in)) if asked_in != session => Err(Refusal::Unknown),
        None => Err(Refusal::Unknown),
        Some((Answered::Waiting, _)) => Ok(true),
        Some((Answered::Approved, _)) if entry.approves() => Ok(false),
        Some((Answered::Refused, _)) if !entry.approves() => Ok(false),
        Some(_) => Err(Refusal::AlreadyDecided),
    })
}
