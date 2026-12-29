// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds waiting for pickup, as a work list, and the actions on the holds ticked
//! there (docs/specs/circulation/holds.md, items 26 to 40).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// The page of the holds waiting for pickup.
#[derive(Template)]
#[template(path = "staff_waiting_holds.html")]
pub struct StaffWaitingHolds<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// What the last action did, one line per outcome.
    pub notices: Vec<Notice>,
    /// The barcode collected last, sent back with the next reading.
    pub collected: String,
    /// The branch chosen, sent back with an action.
    pub branch: Option<i64>,
    /// The page shown, sent back with an action.
    pub page: usize,
    /// Today, `YYYY-MM-DD`: the earliest last day the form offers.
    pub today: String,
    /// The library's cancellation reasons, by id and name.
    pub reasons: Vec<(i64, String)>,
    /// Whether the list offers every branch at once.
    pub every: bool,
    /// The pickup branches; none selected means every branch.
    pub branches: Vec<DeskOption>,
    /// The holds of each group and the total, in one sentence.
    pub counts: String,
    /// "Holds 1 to 50 of 120", when there is any.
    pub range: Option<String>,
    /// The heading of the holds below, with how many they are.
    pub passed_on_heading: String,
    /// The holds that took the Item of an expired one by themselves, on every page.
    pub passed_on: Vec<PassedOnView>,
    /// The heading of the Items below, with how many they are.
    pub left_heading: String,
    /// The Items whose hold ended by itself and that no other hold took, on every page.
    pub left: Vec<LeftOnShelfView>,
    /// The heading of the requests below, with how many they are.
    pub queued_heading: String,
    /// The holds still in the queue whose patrons asked to cancel, on every page.
    pub queued: Vec<QueuedRequestView>,
    /// The groups with rows on this page, in the page's order.
    pub groups: Vec<WaitingGroupView>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// A hold that took the Item of an expired one by itself, and what to do with the Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedOnView {
    /// The barcode of the Item, or a dash.
    pub barcode: String,
    /// The title.
    pub title: String,
    /// The patron, surname first.
    pub patron: String,
    /// The holds part of the patron's record; none for a patron out of sight.
    pub patron_url: Option<String>,
    /// The branch whose hold shelf has the Item.
    pub at: String,
    /// What to do with the Item.
    pub next: String,
    /// The day it passed to this hold, as shown.
    pub since: String,
    /// The slip to print, when the Item waits here.
    pub slip_url: Option<String>,
}

/// An Item to take off the hold shelf, whose hold ended by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOnShelfView {
    /// The barcode of the Item, or a dash.
    pub barcode: String,
    /// The title.
    pub title: String,
    /// The branch whose hold shelf has the Item.
    pub at: String,
    /// The day the hold ended, as shown.
    pub since: String,
}

/// A hold still in the queue whose patron asked the staff to cancel it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedRequestView {
    /// The hold, ticked to cancel it.
    pub hold: i64,
    /// The patron, surname first.
    pub patron: String,
    /// The holds part of the patron's record; none for a patron out of sight.
    pub patron_url: Option<String>,
    /// The title.
    pub title: String,
    /// The pickup branch.
    pub pickup: String,
    /// Its place in the queue.
    pub priority: u32,
    /// The day the patron asked, as shown.
    pub asked_on: String,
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
    /// The hold, ticked to act on it.
    pub hold: i64,
    /// The patron, surname first.
    pub patron: String,
    /// The holds part of the patron's record, where the hold is cancelled. None for a patron out of sight.
    pub patron_url: Option<String>,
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
    /// Its slip, to print.
    pub slip_url: String,
}
