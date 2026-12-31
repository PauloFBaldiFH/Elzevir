// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles with holds in their queue, and the queue of one of them
//! (docs/specs/circulation/holds.md, items 52 to 60).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// The page of the titles with a queue.
#[derive(Template)]
#[template(path = "staff_hold_queues.html")]
pub struct StaffHoldQueues<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many titles have a queue, in one sentence.
    pub summary: String,
    /// The way to the long queues alone, or back to every one; none when no queue is long.
    pub long: Option<QueuesShown>,
    /// "Titles 1 to 50 of 120", when there is any.
    pub range: Option<String>,
    /// The orders offered: address, name, and whether it is the one shown.
    pub orders: Vec<(String, String, bool)>,
    /// The titles of this page.
    pub rows: Vec<QueuedTitleView>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// A link to the other set of queues: the long ones, or every one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuesShown {
    /// Its address.
    pub url: String,
    /// What it shows.
    pub text: String,
}

/// A title with a queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedTitleView {
    /// The page of its queue.
    pub url: String,
    /// The title.
    pub title: String,
    /// The main contributor.
    pub author: Option<String>,
    /// Holds in the queue.
    pub queued: u32,
    /// Items in circulation.
    pub copies: u32,
    /// How many more Items a long queue asks for.
    pub to_buy: Option<u32>,
    /// The day the oldest hold was placed, as shown.
    pub oldest: String,
}

/// The page of the queue of a title.
#[derive(Template)]
#[template(path = "staff_hold_queue.html")]
pub struct StaffHoldQueue<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// The page's own address, which the move is posted to.
    pub address: String,
    /// The titles with a queue.
    pub back_url: &'static str,
    /// The title.
    pub title: String,
    /// The main contributor.
    pub author: Option<String>,
    /// The holds and the Items in circulation, in one sentence.
    pub summary: String,
    /// The Items at each branch: its name, on the shelf, out, out of circulation.
    pub copies: Vec<(String, u32, u32, u32)>,
    /// What the move did, or why it was refused.
    pub notice: Option<Notice>,
    /// Buying more Items, when the queue is long or the operator may suggest it.
    pub purchase: Option<QueuePurchase>,
    /// The holds already set aside.
    pub set_aside: Vec<QueueRowView>,
    /// The pickup branches to choose from; empty when there is no choice.
    pub pickups: Vec<DeskOption>,
    /// The pickup branch chosen, sent back with a move.
    pub pickup: Option<i64>,
    /// "Holds 1 to 50 of 120", when there is any.
    pub range: Option<String>,
    /// The queue's rows on this page.
    pub rows: Vec<QueueRowView>,
    /// Who may move a hold, when this account may not.
    pub read_only: Option<String>,
    /// The form that moves a hold; `None` when there is nothing to move.
    pub move_form: Option<MoveForm>,
    /// The page shown, sent back with a move.
    pub page: usize,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

impl StaffHoldQueue<'_> {
    /// Whether the row takes the focus as the page opens: the hold just moved, or else the
    /// first one.
    #[must_use]
    pub fn focused(&self, index: &usize) -> bool {
        let chosen = self.rows.iter().position(|row| row.chosen);
        *index == chosen.unwrap_or(0)
    }
}

/// What the queue says about buying more Items of the title
/// (docs/specs/circulation/holds.md, item 61).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuePurchase {
    /// That the queue is long, and how many Items it calls for.
    pub long: Option<String>,
    /// The suggestion the library already works on.
    pub made: Option<QueueSuggestion>,
    /// The form that suggests the purchase.
    pub suggest_url: Option<String>,
}

/// A purchase suggestion in progress for the title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueSuggestion {
    /// Its page.
    pub url: String,
    /// The day it was made and where it stands.
    pub text: String,
}

/// What the form that moves a hold needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveForm {
    /// The last position of the queue.
    pub last: usize,
    /// The position typed before a refusal.
    pub position: String,
    /// The reason typed before a refusal.
    pub reason: String,
    /// Most characters of the reason.
    pub longest_reason: usize,
}

/// One hold of the title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueRowView {
    /// The hold.
    pub hold: i64,
    /// Its position in the whole queue; 0 when set aside.
    pub position: u32,
    /// Whether it is the hold just moved, or refused.
    pub chosen: bool,
    /// The patron, surname first.
    pub patron: String,
    /// The holds part of the patron's record. None for a patron out of sight.
    pub patron_url: Option<String>,
    /// The day it was placed, as shown.
    pub placed_on: String,
    /// The pickup branch.
    pub pickup: String,
    /// Any Item of the title, or the one it asks for.
    pub wants: String,
    /// Where it stands.
    pub state: String,
    /// The Item it asks for, or the one set aside for it.
    pub barcode: Option<String>,
    /// The way to its recall and what it says, for who may ask for a loan to be returned
    /// sooner (docs/specs/circulation/recall.md, items 19 and 20).
    pub recall: Option<(String, String)>,
    /// The History of the hold.
    pub history_url: Option<String>,
}
