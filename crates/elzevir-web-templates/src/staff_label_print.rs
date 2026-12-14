// SPDX-License-Identifier: GPL-3.0-or-later
//! The print form of a label batch (docs/specs/catalog/labels.md, items 61 and 62).

use askama::Template;

use crate::{I18n, PrintChoice, PrintTab};

/// One starting position on the picture of the sheet (item 61, case 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartPosition {
    /// Its number, in reading order from 1.
    pub number: u16,
    /// Whether printing starts here.
    pub checked: bool,
    /// Whether it comes before the start, so is taken as already used.
    pub used: bool,
}

/// The print form, its preview and its report (items 61 and 62).
#[derive(Template)]
#[template(path = "staff_label_print.html")]
pub struct StaffLabelPrint<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// "Print batch 12", or "Print labels" for Items chosen on the spot.
    pub title: String,
    /// Where "back" goes and its words.
    pub back: (String, String),
    /// Where the form asks again.
    pub action: String,
    /// The `head` and `item` fields that name Items chosen on the spot, sent again.
    pub fields: Vec<(String, String)>,
    /// Why Items chosen on the spot are too many to print, if they are.
    pub too_many: Option<String>,
    /// Whether the form offers the CSV (a barcode range has none).
    pub csv: bool,
    /// What the form says about what it prints, above the choices: for a barcode range,
    /// the numbers and that printing reserves none.
    pub notes: Vec<String>,
    /// The designs offered.
    pub designs: Vec<PrintChoice>,
    /// The labels sheets offered.
    pub sheets: Vec<PrintChoice>,
    /// "No adjustment", then the printer adjustments offered.
    pub adjustments: Vec<PrintChoice>,
    /// The sheet's columns, for laying out the positions.
    pub columns: u8,
    /// The sheet's positions.
    pub positions: Vec<StartPosition>,
    /// Why there is no Item to print, if there is none.
    pub empty: Option<String>,
    /// Whether no design or no labels sheet is in use.
    pub missing: bool,
    /// How many Items, labels and pages the print takes, once planned.
    pub summary: Option<String>,
    /// The first page as SVG.
    pub preview: Option<String>,
    /// The print report, line by line.
    pub report: Vec<String>,
}
