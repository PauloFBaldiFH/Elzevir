// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a change of the catalog (docs/specs/catalog/undo.md, section 5): what would go
//! back, and what came of it.

use askama::Template;

use crate::I18n;

/// What a change did, before undoing it (item 27).
#[derive(Template)]
#[template(path = "staff_undo.html")]
pub struct UndoPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// What goes back and what stays, in a sentence.
    pub hint: String,
    /// Where the form goes.
    pub endpoint: String,
    /// Who made the change, and when.
    pub about: String,
    /// What goes back; empty when nothing can.
    pub kept: Vec<String>,
    /// "and 12 more", when the page does not name all.
    pub more: Option<String>,
}

/// What came of undoing a change (item 28).
#[derive(Template)]
#[template(path = "staff_undone.html")]
pub struct UndonePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Whether something went back.
    pub done: bool,
    /// What did, or that nothing did.
    pub said: String,
    /// What stays as it is, what the change created and what no longer fits, a line each.
    pub lines: Vec<String>,
    /// Where to undo the undoing.
    pub redo: Option<String>,
}
