// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel of records a new one may repeat (docs/specs/catalog/record-creation.md,
//! items 32 to 34).

use askama::Template;

use crate::I18n;

/// The candidates and "Create anyway", shown above the creation form's buttons.
#[derive(Template)]
#[template(path = "staff_duplicates.html")]
pub struct DuplicatesPanel<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The stored records, ISBN ones first.
    pub candidates: Vec<DuplicateView>,
}

/// One stored record the new one may repeat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateView {
    /// The Instance title.
    pub title: String,
    /// Main contributor and date, as one line.
    pub detail: Option<String>,
    /// Why it was found, as a Fluent key.
    pub why_key: &'static str,
    /// The listing page of its family.
    pub page: String,
    /// For a new family: its Work, which can take the new Instance instead (item 34).
    pub use_work: Option<i64>,
}
