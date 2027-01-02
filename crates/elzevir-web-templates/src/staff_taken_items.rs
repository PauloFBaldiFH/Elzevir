// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items taken to another place for some days, and those to put back
//! (docs/specs/catalog/temporary-places.md, items 8 to 11).

use askama::Template;

use crate::{BarBranch, I18n, Notice};

/// The locations of one branch, to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeBranch {
    /// The branch.
    pub name: String,
    /// Its locations: number, name, and whether it is the chosen one.
    pub locations: Vec<(i64, String, bool)>,
}

/// What was typed in the form that takes Items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TakeForm {
    /// The barcodes, one to a line.
    pub barcodes: String,
    /// The locations by branch.
    pub branches: Vec<TakeBranch>,
    /// The reason.
    pub reason: String,
    /// The first day.
    pub first: String,
    /// The last day; empty for none.
    pub last: String,
    /// The first day there may be.
    pub today: String,
}

/// An Item that was not taken, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotTaken {
    /// Its barcode, as typed or as kept.
    pub label: String,
    /// Why, and what to do.
    pub why: String,
}

/// An Item in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenRow {
    /// The number of its place.
    pub id: i64,
    /// The Item.
    pub item: i64,
    /// Its barcode, or its number.
    pub barcode: String,
    /// Where the catalog has it.
    pub href: String,
    /// The title of its record.
    pub title: String,
    /// Its call number.
    pub call_number: String,
    /// Its home branch.
    pub branch: String,
    /// Where it is.
    pub at: String,
    /// Where its own place is.
    pub goes: String,
    /// Why it is there.
    pub reason: String,
    /// Its days, in words.
    pub days: String,
    /// Whether it is on loan.
    pub on_loan: bool,
}

/// A location and a reason the list may be narrowed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenGroup {
    /// As the address says it.
    pub value: String,
    /// In words, with how many Items.
    pub label: String,
    /// Whether the list is of it.
    pub selected: bool,
}

/// What is asked before the days of Items change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenConfirm {
    /// The question, with the count.
    pub question: String,
    /// The places.
    pub places: Vec<i64>,
    /// What is done: `encerrar` or `data`.
    pub act: &'static str,
    /// The last day, as sent.
    pub last: String,
    /// The word of the button.
    pub button: String,
}

/// What both lists have around their rows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TakenList {
    /// The branches where the account works.
    pub branches: Vec<BarBranch>,
    /// Whether the list is of every branch.
    pub all: bool,
    /// The branch of the list, as its address says it.
    pub branch: String,
    /// The locations and reasons.
    pub groups: Vec<TakenGroup>,
    /// The one of the list, as its address says it.
    pub group: String,
    /// How many Items there are, in words.
    pub total: String,
    /// "All of them", when they are more than the page shows.
    pub every: Option<String>,
    /// Those of the page.
    pub rows: Vec<TakenRow>,
    /// The number of the page.
    pub page: usize,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// The form that takes Items and the list of those that are away.
#[derive(Template)]
#[template(path = "staff_taken_items.html")]
pub struct TakenItemsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// The Items that were not taken.
    pub left: Vec<NotTaken>,
    /// The form.
    pub form: TakeForm,
    /// What is asked first.
    pub confirm: Option<TakenConfirm>,
    /// The list.
    pub list: TakenList,
}

/// The Items whose temporary place ended.
#[derive(Template)]
#[template(path = "staff_taken_back.html")]
pub struct TakenBackPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// The list.
    pub list: TakenList,
}
