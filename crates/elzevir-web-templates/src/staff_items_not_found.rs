// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items a branch did not find, and the holds no branch can send
//! (docs/specs/circulation/holds-to-pull.md, items 24 to 28).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// The page.
#[derive(Template)]
#[template(path = "staff_items_not_found.html")]
pub struct StaffItemsNotFound<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// The branch the page is of; `None` for every one.
    pub branch: Option<i64>,
    /// Whether the page offers every branch at once.
    pub every: bool,
    /// The branches; none selected means every one.
    pub branches: Vec<DeskOption>,
    /// How many Items there are.
    pub items_total: String,
    /// The Items, in the order of the shelves.
    pub items: Vec<NotFoundRow>,
    /// How many holds there are.
    pub holds_total: String,
    /// The holds, the oldest first.
    pub holds: Vec<StuckRow>,
}

/// An Item not found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFoundRow {
    /// The Item.
    pub item: i64,
    /// Its title.
    pub title: String,
    /// Its call number.
    pub call_number: String,
    /// Its barcode.
    pub barcode: String,
    /// The branch and the location it should be at.
    pub place: String,
    /// When it was looked for, and who did.
    pub noted: String,
    /// The name of its button.
    pub found_label: String,
    /// The page where its status changes.
    pub status_url: String,
}

/// A hold no branch can send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StuckRow {
    /// The title.
    pub title: String,
    /// The queue of the title, for who may open it.
    pub queue_url: Option<String>,
    /// Where the patron picks it up.
    pub pickup: String,
    /// Since when it counts.
    pub since: String,
    /// Why nobody can send it.
    pub reason: String,
}
