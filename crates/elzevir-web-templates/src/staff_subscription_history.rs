// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff form of a subscription's history
//! (docs/specs/serials/history-and-alerts.md, item 4).

use std::collections::BTreeMap;

use askama::Template;

use crate::I18n;

/// The history form (item 4).
#[derive(Template)]
#[template(path = "staff_subscription_history.html")]
pub struct StaffSubscriptionHistory<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// The heading, naming the title.
    pub heading: String,
    /// The subscription page's address, for "Back" and "Cancel".
    pub back: String,
    /// Where the form posts.
    pub action: String,
    /// Whether receiving still changes the lists, in words.
    pub intro: String,
    /// Refusals that belong to no field.
    pub refused: Vec<String>,
    /// Refusals by field name.
    pub errors: BTreeMap<&'static str, String>,
    /// The mark of the history as read, which the form sends back.
    pub read: String,
    /// The start date, as typed.
    pub start: String,
    /// The end date, as typed.
    pub end: String,
    /// The received list, as typed.
    pub received: String,
    /// The missing list, as typed.
    pub missing: String,
    /// The staff note, as typed.
    pub staff_note: String,
    /// The public note, as typed.
    pub public_note: String,
}
