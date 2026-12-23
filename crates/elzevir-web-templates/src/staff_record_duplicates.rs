// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of possible duplicates (docs/specs/catalog/record-merge.md, section 11).

use askama::Template;

use crate::I18n;

/// One page of groups of possible duplicates, or of the pairs told apart.
#[derive(Template)]
#[template(path = "staff_record_duplicates.html")]
pub struct RecordDuplicatesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Why nothing was done.
    pub problem: Option<&'a str>,
    /// What was just done.
    pub done: Option<String>,
    /// The groups of this page.
    pub groups: Vec<RecordGroupView>,
    /// The pairs told apart of this page.
    pub pairs: Vec<ApartPairView>,
    /// Whether the page has the pairs told apart, and not the groups.
    pub apart: bool,
    /// "12 groups".
    pub total: String,
    /// This page, from 1.
    pub page: usize,
    /// The previous page's address, if any.
    pub previous: Option<String>,
    /// The next page's address, if any.
    pub next: Option<String>,
}

/// Records that share a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordGroupView {
    /// The numbers they share.
    pub why: String,
    /// The first ones, the one of most Items first.
    pub members: Vec<RecordDuplicateView>,
    /// "And 45 more records", when they are not all shown.
    pub more: Option<String>,
    /// Whether they are so many that the number is wrong in the records.
    pub wrong_number: bool,
}

/// One record of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordDuplicateView {
    /// Its number.
    pub id: i64,
    /// Its title.
    pub title: String,
    /// Where it is in the catalog.
    pub href: String,
    /// Its main name, publisher, date, Items and number.
    pub detail: String,
    /// Its merge dialog, with the first of the group chosen; `None` for that one.
    pub merge: Option<(String, String)>,
    /// How "Not the same" names the rest of the group, joined by commas; `None` when they are
    /// too many.
    pub others: Option<String>,
}

/// Two records told apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApartPairView {
    /// The number of one, as it was told.
    pub one: i64,
    /// The number of the other.
    pub other: i64,
    /// The title and the number of what stands for each now.
    pub titles: [(String, String); 2],
}
