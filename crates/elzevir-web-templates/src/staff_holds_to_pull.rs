// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of holds to pull, on the screen and on paper
//! (docs/specs/circulation/holds-to-pull.md, items 7 and 8).

use askama::Template;

use crate::{DeskOption, I18n, Notice, OverdueSort};

/// The page of the holds to pull.
#[derive(Template)]
#[template(path = "staff_holds_to_pull.html")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a mark of its own on the page, read by the template"
)]
pub struct StaffHoldsToPull<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// Whether an Item may be said not to be on the shelf (item 10).
    pub marks_lost: bool,
    /// Where the Items not found are listed, where one branch pulls for each hold: there the
    /// Item is only marked, and the hold goes on (item 24).
    pub not_found_url: Option<&'static str>,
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
    /// Whether the list offers every branch at once.
    pub every: bool,
    /// The branches; none selected means every branch.
    pub branches: Vec<DeskOption>,
    /// Whether the first day comes after the last.
    pub swapped: bool,
    /// The titles with holds older than the first day, in words, and the list with them.
    pub older: Option<(String, String)>,
    /// The rows, in shelf order.
    pub rows: Vec<PullRowView>,
    /// How many titles and Items the whole list asks to pull, in one sentence.
    pub totals: String,
    /// The titles this page shows of the whole list; `None` when it shows them all.
    pub range: Option<String>,
    /// The part shown, as `pagina` takes it, for coming back to it after a form.
    pub part: String,
    /// The chosen order as the filter form sends it; `None` for the default.
    pub order: Option<&'static str>,
    /// The orders of the list.
    pub orders: Vec<OverdueSort>,
    /// The page before.
    pub previous_url: Option<String>,
    /// The page after.
    pub next_url: Option<String>,
    /// The whole list on one page, for the paper, when it has more than one page.
    pub whole_url: Option<String>,
    /// Back from the whole list to its pages.
    pub pages_url: Option<String>,
}

/// One title to pull.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRowView {
    /// Which branch pulls and why, where one does.
    pub pulled_by: Option<String>,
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
    /// The patron record of the first hold. None for a patron out of sight.
    pub patron_url: Option<String>,
    /// The first hold's patron, surname first.
    pub patron: String,
    /// When and where the first hold was placed and is picked up, as shown.
    pub hold_line: String,
    /// "Only this Item" with its barcode, when the first hold asks for one.
    pub only_item: Option<String>,
    /// The note of the first hold, when it has one.
    pub note: Option<String>,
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
