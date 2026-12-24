// SPDX-License-Identifier: GPL-3.0-or-later
//! What a server gives the conversation: a model in service, and the audit.

use super::audit::TurnOutcome;
use super::tools::Tool;
use super::{ModelDialogue, Turn};
use crate::capture_usage::{DailyLimit, ReportedUsage};
use crate::staff::StaffId;

/// Where the conversation goes, for the person who writes in it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Destination {
    /// The provider, as the library named it.
    pub provider: String,
    /// The model.
    pub model: String,
    /// Whether the key is the person's own, and not the library's (item 2.11).
    pub own_key: bool,
}

/// Why a question was not taken.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TurnRefusal {
    /// The account may not use the assistant any more.
    NotPermitted,
    /// A limit of the day leaves no room for another request.
    DailyLimit(DailyLimit),
    /// The audit could not be written, so nothing is sent.
    Unavailable,
}

/// How a turn ended, for the audit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TurnEnd {
    /// The outcome.
    pub outcome: TurnOutcome,
    /// The tools that ran.
    pub tools: Vec<Tool>,
    /// What the provider reported.
    pub usage: Option<ReportedUsage>,
}

impl From<&Turn> for TurnEnd {
    fn from(turn: &Turn) -> Self {
        Self {
            outcome: turn.outcome,
            tools: turn.tools.clone(),
            usage: turn.usage,
        }
    }
}

/// The model in service for one institution. A change of the AI Center puts another host
/// in its place, and the conversations of the old one end with it.
pub trait AssistantHost: Send + Sync {
    /// Where the conversation goes.
    fn destination(&self) -> Destination;

    /// Whether the library accepts questions about patrons (item 2.12).
    fn patrons(&self) -> bool;

    /// An empty dialogue, with the instructions and the tools the library accepts. Nothing is sent.
    ///
    /// # Errors
    /// When the saved choices cannot make one.
    fn dialogue(&self) -> Result<Box<dyn ModelDialogue>, TurnRefusal>;

    /// Commits that `actor` is about to ask, from a blocking context. Send only after
    /// success.
    ///
    /// # Errors
    /// Says why nothing may be sent.
    fn authorize(&self, actor: StaffId) -> Result<i64, TurnRefusal>;

    /// Commits how the turn of this authorization ended, from a blocking context.
    ///
    /// # Errors
    /// Says why it was not written.
    fn finish(&self, actor: StaffId, authorization: i64, end: TurnEnd) -> Result<(), TurnRefusal>;
}
