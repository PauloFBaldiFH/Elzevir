// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription in the "Subscriptions" section of an OPAC record
//! (docs/specs/serials/history-and-alerts.md, item 10).

use crate::{IssueRow, SubscriptionFact};

/// A subscription as the OPAC record shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacSubscriptionView {
    /// The branch its issues go to.
    pub library: String,
    /// Whether it is closed.
    pub closed: bool,
    /// Shelving place, call number, period and missing list, those it has.
    pub facts: Vec<SubscriptionFact>,
    /// Its public note and the history's public note, those written.
    pub notes: Vec<String>,
    /// "The 3 latest issues".
    pub latest_text: String,
    /// Its latest issues, newest first.
    pub latest: Vec<IssueRow>,
}
