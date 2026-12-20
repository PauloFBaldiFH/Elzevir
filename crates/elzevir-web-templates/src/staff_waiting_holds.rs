// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds waiting for pickup, as a work list (docs/specs/circulation/holds.md,
//! items 26 to 30).

use askama::Template;

use crate::{DeskOption, I18n};

/// The page of the holds waiting for pickup.
#[derive(Template)]
#[template(path = "staff_waiting_holds.html")]
pub struct StaffWaitingHolds<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The pickup branches; none selected means every branch.
    pub branches: Vec<DeskOption>,
    /// The holds of each group and the total, in one sentence.
    pub counts: String,
    /// "Holds 1 to 50 of 120", when there is any.
    pub range: Option<String>,
    /// The groups with rows on this page, in the page's order.
    pub groups: Vec<WaitingGroupView>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// The rows of one group on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingGroupView {
    /// The `id` of its heading.
    pub id: &'static str,
    /// The heading, with the group's count.
    pub heading: String,
    /// What the desk does with these holds.
    pub hint: String,
    /// Its rows.
    pub rows: Vec<WaitingRowView>,
}

/// One waiting hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingRowView {
    /// The patron, surname first.
    pub patron: String,
    /// The holds part of the patron's record, where the hold is cancelled.
    pub patron_url: String,
    /// The title.
    pub title: String,
    /// The barcode of the Item set aside, or a dash.
    pub barcode: String,
    /// The pickup branch.
    pub pickup: String,
    /// The day it started waiting, as shown.
    pub since: String,
    /// The last day to pick it up, as shown.
    pub last_day: String,
}
