// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of holds to pull, on the screen and on paper
//! (docs/specs/circulation/holds-to-pull.md, items 7 and 8).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// The page of the holds to pull.
#[derive(Template)]
#[template(path = "staff_holds_to_pull.html")]
pub struct StaffHoldsToPull<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// Whether an Item may be said not to be on the shelf (item 10).
    pub marks_lost: bool,
    /// Whether the patron whose hold ends with it is told.
    pub tells: bool,
    /// The branch the list is of; `None` for every branch.
    pub branch: Option<i64>,
    /// The first day, as the date field takes it.
    pub first: String,
    /// The last day, as the date field takes it.
    pub last: String,
    /// The days and branch of the list in one sentence, for the screen and the paper.
    pub summary: String,
    /// The branches; none selected means every branch.
    pub branches: Vec<DeskOption>,
    /// Whether the first day comes after the last.
    pub swapped: bool,
    /// The rows, in shelf order.
    pub rows: Vec<PullRowView>,
    /// How many titles and Items to pull, in one sentence.
    pub totals: String,
}

/// One title to pull.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRowView {
    /// The first hold.
    pub hold: i64,
    /// The title.
    pub title: String,
    /// Author, edition and date, joined.
    pub byline: Option<String>,
    /// How many Items to pull.
    pub to_pull: u32,
    /// "N patrons waiting, M on the shelf", as shown.
    pub counts: String,
    /// The patron record of the first hold.
    pub patron_url: String,
    /// The first hold's patron, surname first.
    pub patron: String,
    /// When and where the first hold was placed and is picked up, as shown.
    pub hold_line: String,
    /// "Only this Item" with its barcode, when the first hold asks for one.
    pub only_item: Option<String>,
    /// Whether any Item has a copy number, so the column is shown.
    pub has_copy: bool,
    /// The Items that fill the holds, in shelf order.
    pub items: Vec<PullItemView>,
}

/// An Item on the shelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullItemView {
    /// Which.
    pub id: i64,
    /// Its call number, or a dash.
    pub call_number: String,
    /// Its barcode.
    pub barcode: String,
    /// Branch, shelving location and collection, joined.
    pub place: String,
    /// Its copy number, as shown.
    pub copy: Option<String>,
}
