// SPDX-License-Identifier: GPL-3.0-or-later
//! The labels to replace after a change of call numbers
//! (docs/specs/catalog/call-number.md, section 47).

use askama::Template;

use crate::{I18n, Notice, PrintChoice, PrintTab};

/// The queue, one way of standing at a time.
#[derive(Template)]
#[template(path = "staff_spine_labels.html")]
pub struct StaffSpineLabels<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of labels and cards.
    pub tabs: Vec<PrintTab>,
    /// What was just done, or why it was not.
    pub notice: Option<Notice>,
    /// The ways a label stands.
    pub views: Vec<SpineLabelView>,
    /// The stable name of the one shown.
    pub standing: &'static str,
    /// The home branches to choose from; none when the queue has a single one.
    pub branches: Vec<PrintChoice>,
    /// The branch chosen, or empty.
    pub branch: String,
    /// The batch of call numbers chosen.
    pub batch: Option<i64>,
    /// The page shown.
    pub page: usize,
    /// Whether the labels shown were told by a person.
    pub told: bool,
    /// The labels of the page.
    pub rows: Vec<SpineLabelRow>,
    /// Address of the page before.
    pub previous_url: Option<String>,
    /// Address of the next page.
    pub next_url: Option<String>,
}

/// One way a label stands, with how many do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineLabelView {
    /// Its address.
    pub url: String,
    /// Its name.
    pub label: String,
    /// How many labels.
    pub count: u64,
    /// Whether it is the one shown.
    pub chosen: bool,
}

/// One label of the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineLabelRow {
    /// The Item and the number shown, as the form sends them.
    pub pick: String,
    /// The barcode, or the Item's number after `#`.
    pub barcode: String,
    /// The title of its record.
    pub title: String,
    /// Its home branch.
    pub branch: String,
    /// The number on the label the book has, or that it has none, in words.
    pub on_book: String,
    /// The number of the Item, if it has one.
    pub number: Option<String>,
    /// The last batch that changed it.
    pub batch: i64,
    /// When, and who, told something of the label.
    pub told: Option<String>,
}
