// SPDX-License-Identifier: GPL-3.0-or-later
//! The barcode range form of the Batches tab (docs/specs/catalog/labels.md, item 71).

use askama::Template;

use crate::{I18n, PrintChoice, PrintTab};

/// `GET /equipe/etiquetas/lotes/faixa`: the numbers of a range, typed or the next free
/// barcodes of the library's format.
#[derive(Template)]
#[template(path = "staff_label_range.html")]
pub struct StaffLabelRange<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// Where the form goes: the range's print form.
    pub action: String,
    /// Whether the next free barcodes are chosen instead of from and to.
    pub next_free: bool,
    /// From, as typed.
    pub from: String,
    /// To, as typed.
    pub to: String,
    /// The count of next free barcodes, as typed.
    pub count: String,
    /// The library's format in words, when it gives barcodes; `None` when it is off,
    /// so the next free barcodes are not offered.
    pub format: Option<String>,
    /// The branches with a barcode prefix, for the branch format; empty otherwise.
    pub branches: Vec<PrintChoice>,
    /// Why the range was refused, in words.
    pub refused: Option<String>,
}
