// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the block editor (docs/specs/operations/reports.md, "Page of the block editor").

use askama::Template;

use crate::I18n;

/// A report to build or change with blocks. The form carries the definition both ways.
#[derive(Template)]
#[template(path = "report_editor.html")]
pub struct ReportEditor<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session token of the form.
    pub csrf: &'a str,
    /// Where the form goes: the address of the page itself.
    pub action: &'a str,
    /// The report in the library, once it was saved.
    pub id: Option<i64>,
    /// Its latest revision when the page was opened, 0 for a new report.
    pub revision: i64,
    /// Its title.
    pub name: &'a str,
    /// The definition as JSON, empty for an empty board.
    pub definition: &'a str,
    /// Says that the blocks come from an earlier revision.
    pub source: Option<String>,
    /// Says what the blocks are a copy of.
    pub copied: Option<String>,
    /// Whether the blocks are not those of the library, so leaving would lose something.
    pub unsaved: bool,
    /// Says that it was just saved.
    pub saved: Option<String>,
    /// Why it was not saved.
    pub refusal: Option<&'a str>,
    /// The revision that was saved in between, to look at or to save over.
    pub newer: Option<i64>,
}
