// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of an entity beyond the catalog (docs/specs/catalog/history.md,
//! section 5).

use askama::Template;

use crate::I18n;

/// A patron's History, a page at a time, newest first.
#[derive(Template)]
#[template(path = "staff_patron_trail.html")]
pub struct StaffPatronTrail<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The patron's name.
    pub name: String,
    /// The patron's card number.
    pub cardnumber: String,
    /// The patron's record, to go back.
    pub record: String,
    /// The lines of the page.
    pub lines: Vec<TrailLine>,
    /// How many lines the whole History has.
    pub total: u64,
    /// This page, from 1.
    pub page: u64,
    /// How many pages there are, at least 1.
    pub pages: u64,
}

impl StaffPatronTrail<'_> {
    /// The address of another page of the same History.
    #[must_use]
    pub fn page_link(&self, page: u64) -> String {
        format!("{}/historico?pagina={page}", self.record)
    }
}

/// One line of a History.
pub struct TrailLine {
    /// When, `YYYY-MM-DDTHH:MM:SSZ`; empty before the log kept times.
    pub at: String,
    /// When, as shown until the script puts it in the viewer's time.
    pub when: String,
    /// Who: the staff login, or the words for no account.
    pub who: String,
    /// The branch the operation was made at, when the log says it.
    pub desk: Option<String>,
    /// What, in the words of the screen.
    pub what: String,
    /// For a change of a record, each part with what it was and became.
    pub changes: Vec<TrailChange>,
    /// Where to undo it, for the last change of a block of the catalog or of an
    /// authority's name (undo.md, item 25).
    pub undo: Option<String>,
    /// The merges of authorities the entry made and that can be undone: the words and the
    /// address (authority-merge.md, item 61).
    pub unmerge: Vec<(String, String)>,
}

/// A part a change touched.
pub struct TrailChange {
    /// The part's label.
    pub part: String,
    /// What it was and became; `None` where the History does not show the values.
    pub values: Option<(String, String)>,
}

/// The History of an Item or another entity, a page at a time, newest first.
#[derive(Template)]
#[template(path = "staff_entity_trail.html")]
pub struct StaffEntityTrail<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The page's area in the bar.
    pub scope: &'static str,
    /// What the History is of, as a heading.
    pub about: String,
    /// The way back: the address and its words.
    pub back: (String, String),
    /// What the page holds and what it leaves out.
    pub hint: String,
    /// The lines of the page.
    pub lines: Vec<TrailLine>,
    /// How many lines the whole History has.
    pub total: u64,
    /// This page, from 1.
    pub page: u64,
    /// How many pages there are, at least 1.
    pub pages: u64,
    /// The page's own address, without the page number.
    pub address: String,
}

impl StaffEntityTrail<'_> {
    /// The address of another page of the same History.
    #[must_use]
    pub fn page_link(&self, page: u64) -> String {
        format!("{}?pagina={page}", self.address)
    }
}
