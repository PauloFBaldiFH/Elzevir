// SPDX-License-Identifier: GPL-3.0-or-later
//! The imports already made, and undoing one (docs/specs/catalog/undoing-an-import.md, items
//! 28 to 35).

use askama::Template;

use crate::{I18n, RecordBatchLeft};

/// An import in the list of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastImportListed {
    /// Its page.
    pub href: String,
    /// Its number.
    pub number: i64,
    /// Where the records came from.
    pub from: String,
    /// Who imported and when.
    pub who: String,
    /// How many records entered, and whether it stopped or was undone.
    pub state: String,
}

/// The list of the imports (item 28).
#[derive(Template)]
#[template(path = "staff_past_imports.html")]
pub struct PastImports<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many there are.
    pub summary: String,
    /// The ones of this page.
    pub rows: Vec<PastImportListed>,
    /// The page before.
    pub previous_url: Option<String>,
    /// The page after.
    pub next_url: Option<String>,
}

/// Records that stay, with their reasons.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PastImportLeft {
    /// A line for each reason, with how many.
    pub counts: Vec<String>,
    /// The records of this page.
    pub records: Vec<RecordBatchLeft>,
    /// "The first 100 of 480", when the page has no others.
    pub shown: Option<String>,
}

/// An undoing that is going on (item 33).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PastImportProgress {
    /// How many records were looked at.
    pub done: usize,
    /// Of how many.
    pub of: usize,
}

/// An import confirmed to be written at once that has more to write.
pub struct PastImportGoOn {
    /// "1024 of 5000 titles written."
    pub written: String,
    /// The page that goes on with it, for who may.
    pub url: Option<String>,
    /// Why this person cannot go on with it.
    pub why_not: Option<String>,
}

/// What one import did (item 30).
#[derive(Template)]
#[template(path = "staff_past_import.html")]
pub struct PastImport<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// This page.
    pub url: String,
    /// "Import 12".
    pub title: String,
    /// Where the records came from.
    pub from: String,
    /// Who imported and when.
    pub who: String,
    /// What it did, a line for each count.
    pub did: Vec<String>,
    /// That it, or its undoing, stopped midway.
    pub stopped: Vec<String>,
    /// How far it went and where it goes on, when it was confirmed whole and did not end.
    pub go_on: Option<PastImportGoOn>,
    /// How far its undoing is, while it goes on.
    pub progress: Option<PastImportProgress>,
    /// Who undid it and when.
    pub undone: Option<String>,
    /// How many records went back, once any undoing began.
    pub back: Option<String>,
    /// Where it is undone, for who may; `None` when there is nothing to undo.
    pub undo_url: Option<String>,
    /// That what was kept is gone, or for how long it is kept.
    pub kept: Option<String>,
    /// The records its undoing left.
    pub left: PastImportLeft,
    /// The page before.
    pub previous_url: Option<String>,
    /// The page after.
    pub next_url: Option<String>,
}

/// What undoing an import would do (item 31).
#[derive(Template)]
#[template(path = "staff_past_import_undo.html")]
pub struct PastImportUndo<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// "Undo import 12".
    pub title: String,
    /// Where the records came from.
    pub from: String,
    /// Who imported and when.
    pub who: String,
    /// That the undoing stopped.
    pub problem: Option<String>,
    /// What goes to the bin and what goes back, a line for each.
    pub does: Vec<String>,
    /// The button's text; `None` when no record can go back.
    pub button: Option<String>,
    /// Where the button goes.
    pub endpoint: String,
    /// The page of the import.
    pub import_url: String,
    /// The records that stay.
    pub left: PastImportLeft,
}
