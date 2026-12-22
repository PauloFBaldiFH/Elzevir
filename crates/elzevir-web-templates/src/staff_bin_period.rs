// SPDX-License-Identifier: GPL-3.0-or-later
//! How long the bin keeps what was deleted, under Administration
//! (docs/specs/catalog/record-bin.md, items 47 to 49).

use askama::Template;

use crate::I18n;

/// `GET /equipe/admin/lixeira`.
#[derive(Template)]
#[template(path = "staff_bin_period.html")]
pub struct BinPeriodPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The version of the settings the form edits.
    pub row_version: i64,
    /// The most days it takes.
    pub most: u16,
    /// Whether "for ever" is marked.
    pub for_ever: bool,
    /// The days, as typed or as saved.
    pub days: String,
    /// The period in force and where it comes from.
    pub source: String,
    /// How many deletions are past it now.
    pub past: Option<String>,
    /// How many would be past what was typed, when asked.
    pub preview: Option<String>,
    /// Whether the operator may see the bin, for the link to it.
    pub opens_bin: bool,
    /// Whether the library saved a period, so that it can go back to the default.
    pub saved: bool,
    /// The last change, which can be undone.
    pub last: Option<String>,
    /// What the last command did.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}
