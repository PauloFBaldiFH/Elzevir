// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of purchase suggestions (docs/specs/acquisitions/suggestions.md).

use askama::Template;

use crate::{I18n, Notice};

/// One of the two reason lists, as the page draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReasonListView {
    /// The list's stored name, sent back with the forms (`reader` or `staff`).
    pub list: &'static str,
    /// Its heading.
    pub title: String,
    /// What the library uses it for.
    pub hint: String,
    /// Each reason, by id and name.
    pub reasons: Vec<(i64, String)>,
}

/// The reasons readers and staff give for a suggestion (item 13).
#[derive(Template)]
#[template(path = "staff_suggestion_reasons.html")]
pub struct StaffSuggestionReasons<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The reader list, then the staff list.
    pub lists: Vec<ReasonListView>,
}
