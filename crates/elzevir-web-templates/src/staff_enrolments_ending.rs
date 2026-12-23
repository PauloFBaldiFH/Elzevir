// SPDX-License-Identifier: GPL-3.0-or-later
//! The enrolments about to end, as a work list
//! (docs/specs/circulation/expiry-notices.md, items 17 to 22).

use askama::Template;

use crate::{I18n, OverdueSort};

/// The page of the enrolments about to end.
#[derive(Template)]
#[template(path = "staff_enrolments_ending.html")]
pub struct StaffEnrolmentsEnding<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Whose enrolments, and the days the list goes through; or that the library asked for
    /// no warning.
    pub intro: String,
    /// "Patrons 1 to 50 of 120", or that no enrolment is about to end; none when the
    /// library asked for no warning.
    pub status: Option<String>,
    /// The orders the list can take, the current one marked.
    pub orders: Vec<OverdueSort>,
    /// The patrons of this page.
    pub rows: Vec<EndingRow>,
    /// The change of many patrons with the filter of this list, when it has any.
    pub change_url: Option<String>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// A patron whose enrolment is about to end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndingRow {
    /// The record.
    pub url: String,
    /// The name.
    pub name: String,
    /// The card number.
    pub cardnumber: String,
    /// The category.
    pub category: String,
    /// The last day of the enrolment.
    pub expires: String,
}
