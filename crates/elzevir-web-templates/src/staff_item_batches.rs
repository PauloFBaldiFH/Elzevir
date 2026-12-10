// SPDX-License-Identifier: GPL-3.0-or-later
//! The item batches screen: a list of barcodes or Item numbers and its report
//! (docs/specs/catalog/item-batches.md, items 1 to 6).

use askama::Template;

use crate::I18n;

/// The item batches page.
#[derive(Template)]
#[template(path = "staff_item_batches.html")]
pub struct StaffItemBatches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Whether the list holds Item numbers rather than barcodes.
    pub numbers: bool,
    /// The list, as typed or as the file held it, so a correction reads it again.
    pub list: String,
    /// Why the list was refused, in words.
    pub refused: Option<String>,
    /// The report of the list just read.
    pub report: Option<ItemBatchReport>,
}

/// The report of a list (item 6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemBatchReport {
    /// The counts, in words.
    pub summary: String,
    /// The Items found, in the list's order.
    pub rows: Vec<ItemBatchRow>,
    /// The lines no Item answers, as typed.
    pub missing: Vec<String>,
}

/// One Item found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemBatchRow {
    /// Its barcode, or the line that found it.
    pub barcode: String,
    /// The title of its record.
    pub title: String,
    /// Its call number.
    pub call_number: String,
    /// Its home branch.
    pub branch: String,
    /// Its status, in words.
    pub status: String,
    /// Whether it is on loan.
    pub on_loan: bool,
}
