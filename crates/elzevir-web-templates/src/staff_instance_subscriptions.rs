// SPDX-License-Identifier: GPL-3.0-or-later
//! The subscriptions dialog of an Instance block
//! (docs/specs/serials/history-and-alerts.md, item 9).

use askama::Template;

use crate::{I18n, IssueRow, SubscriptionFact};

/// The body of the subscriptions dialog: each subscription of the Instance, oldest first,
/// with where its issues go, its notes, its missing list and its latest issues.
#[derive(Template)]
#[template(path = "staff_instance_subscriptions.html")]
pub struct InstanceSubscriptionsDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Instance's title.
    pub title: String,
    /// Its subscriptions.
    pub subscriptions: Vec<InstanceSubscriptionView>,
}

/// A subscription as the dialog shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceSubscriptionView {
    /// "Subscription 12", its heading.
    pub heading: String,
    /// Its page, for staff who may see the subscriptions.
    pub href: Option<String>,
    /// Whether it is open, expired or closed, in words.
    pub state: String,
    /// The state's chip class.
    pub state_class: &'static str,
    /// Branch, shelving place, call number, notes and missing list.
    pub facts: Vec<SubscriptionFact>,
    /// Its latest issues, newest first.
    pub latest: Vec<IssueRow>,
}

impl InstanceSubscriptionsDialog<'_> {
    /// "2 subscriptions".
    #[must_use]
    pub fn total_text(&self) -> String {
        self.t.get_numbers(
            "instance-subscriptions-total",
            &[(
                "count",
                u64::try_from(self.subscriptions.len()).unwrap_or(u64::MAX),
            )],
        )
    }
}
