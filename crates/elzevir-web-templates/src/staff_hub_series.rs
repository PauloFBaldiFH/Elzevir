// SPDX-License-Identifier: GPL-3.0-or-later
//! The dialog that turns a Hub into a series (docs/specs/catalog/series.md, items 5 and 6).

use askama::Template;

use crate::I18n;

/// The body of the series dialog: what changes, the series title and a number for each
/// Work of the Hub.
#[derive(Template)]
#[template(path = "staff_hub_series.html")]
pub struct HubSeriesDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Hub.
    pub hub: i64,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// The Hub's title, shown as what goes away.
    pub hub_title: String,
    /// The series title the dialog suggests (item 5).
    pub title: String,
    /// The Hub's Works, in the order the family lists them.
    pub works: Vec<SeriesWorkView>,
    /// The listing page that opens the first Work's family afterwards (item 6).
    pub family: Option<String>,
}

/// A Work of the Hub in the series dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesWorkView {
    /// The Work.
    pub id: i64,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Its preferred title.
    pub title: String,
    /// "Work 12", in the interface language.
    pub number: String,
}
