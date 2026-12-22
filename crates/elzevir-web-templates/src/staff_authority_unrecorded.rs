// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of headings that no authority record names
//! (docs/specs/catalog/authority-merge.md, items 50 to 54).

use askama::Template;

use crate::I18n;

/// One page of headings without an authority record.
#[derive(Template)]
#[template(path = "staff_authority_unrecorded.html")]
pub struct UnrecordedHeadingsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session, for the merge dialog.
    pub csrf: &'a str,
    /// Whether the library has authority records.
    pub has_records: bool,
    /// The rows of this page.
    pub rows: Vec<UnrecordedHeadingView>,
    /// This page, from 1.
    pub page: usize,
    /// How many pages there are.
    pub pages: usize,
    /// How many headings there are in all.
    pub total: u64,
}

/// One heading as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnrecordedHeadingView {
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Its heading.
    pub heading: String,
    /// Its class, vocabulary and use, such as "Subject · lcsh · 3 Works".
    pub detail: String,
    /// Its Works dialog (authorities.md, item 31).
    pub works: String,
    /// Its merge dialog.
    pub merge: String,
}

impl UnrecordedHeadingsPage<'_> {
    /// "12 headings without an authority record, page 1 of 2".
    #[must_use]
    pub fn total_text(&self) -> String {
        let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
        self.t.get_numbers(
            "unrecorded-headings-total",
            &[
                ("count", self.total),
                ("page", number(self.page)),
                ("pages", number(self.pages)),
            ],
        )
    }
}
