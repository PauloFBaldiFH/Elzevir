// SPDX-License-Identifier: GPL-3.0-or-later
//! The two entries of a turn in the audit log. Neither has a word of what was said.

use serde::Serialize;

use super::tools::Tool;
use crate::capture_usage::{Allowance, Profile, ReportedUsage};

/// How a turn ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnOutcome {
    /// The model wrote its answer.
    Answered,
    /// A ceiling of the turn came first.
    Cut,
    /// The person stopped it. A request may have left, so it counts in the limits.
    Stopped,
    /// No usable answer, and a request may have left.
    Failed,
    /// Nothing left for the provider, so the question spends no allowance.
    NotSent,
}

/// One phase of a turn.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum TurnEvent {
    /// Committed before anything is sent.
    Authorized {
        /// Provider and model.
        profile: Profile,
        /// Whether it goes with a key of the person's own, outside the library's account
        /// and its limits.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        own_key: bool,
        /// Checked by the writer and left out of the audit.
        #[serde(skip)]
        allowance: Allowance,
    },
    /// Committed when the turn ends.
    Finished {
        /// Sequence of the same operator's authorization.
        authorization: i64,
        /// How it ended.
        outcome: TurnOutcome,
        /// The tools that ran, in order.
        tools: Vec<Tool>,
        /// The sum of the steps that reported it. `None` when no step did.
        usage: Option<ReportedUsage>,
    },
}

impl TurnEvent {
    /// The kind of the entry.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Authorized { .. } => "assistant.turn_authorized",
            Self::Finished { .. } => "assistant.turn_finished",
        }
    }
}
