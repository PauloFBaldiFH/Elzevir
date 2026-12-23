// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the titles received that wait for cataloging
//! (docs/specs/catalog/quality-rules.md, item 25).

use askama::Template;

use crate::I18n;

/// One title of the list.
pub struct TitleToCatalogView {
    /// The record's number.
    pub instance: i64,
    /// Its title.
    pub title: String,
    /// Where the catalog opens it.
    pub href: Option<String>,
    /// The day it was received.
    pub received: String,
    /// The expected properties it misses, or nothing.
    pub missing: String,
    /// Whether the focus starts on its button.
    pub focused: bool,
}

/// `GET /equipe/acervo/a-catalogar`.
#[derive(Template)]
#[template(path = "staff_titles_to_catalog.html")]
pub struct TitlesToCatalogPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The page shown, from 1.
    pub page: usize,
    /// How many titles wait, in words.
    pub total: String,
    /// Whether a title of the page misses something the library expects.
    pub expects: bool,
    /// The page's titles.
    pub rows: Vec<TitleToCatalogView>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
    /// What the last command did.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}

impl TitlesToCatalogPage<'_> {
    /// The button's name for a screen reader, which says of which title.
    fn done_label(&self, row: &TitleToCatalogView) -> String {
        self.t.get_with("to-catalog-finish-of", "title", &row.title)
    }

    /// Whether the focus starts on the first title, with no button to go back to.
    fn opens(&self) -> bool {
        !self.rows.iter().any(|row| row.focused)
    }
}
