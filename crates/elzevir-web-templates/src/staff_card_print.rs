// SPDX-License-Identifier: GPL-3.0-or-later
//! The print form of cards (docs/specs/circulation/patron-cards.md, items 40 to 43).

use askama::Template;

use crate::{I18n, PrintChoice, PrintTab, StartPosition};

/// The card print form, its previews and its report (items 40 to 42).
#[derive(Template)]
#[template(path = "staff_card_print.html")]
pub struct StaffCardPrint<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// "Print card batch 12".
    pub title: String,
    /// Where "back" goes, and its words.
    pub back: (String, String),
    /// Where the form asks again.
    pub action: String,
    /// The `leitor` fields of patrons listed on the spot, sent again.
    pub fields: Vec<(String, String)>,
    /// Why the patrons listed are more than one print takes, if so.
    pub too_many: Option<String>,
    /// The designs, the chosen one selected.
    pub designs: Vec<PrintChoice>,
    /// No back design, then the back designs.
    pub backs: Vec<PrintChoice>,
    /// The cards sheets.
    pub sheets: Vec<PrintChoice>,
    /// No adjustment, then the adjustments.
    pub adjustments: Vec<PrintChoice>,
    /// The orders.
    pub orders: Vec<PrintChoice>,
    /// Columns of the sheet, for the picture of the starting positions.
    pub columns: u8,
    /// The starting positions.
    pub positions: Vec<StartPosition>,
    /// Why there is nothing to print, if so.
    pub empty: Option<String>,
    /// Whether no design or no sheet is in use.
    pub missing: bool,
    /// How many cards and pages, once planned.
    pub summary: Option<String>,
    /// The first page of fronts as SVG.
    pub preview: Option<String>,
    /// The first page of backs as SVG, with a back design.
    pub back_preview: Option<String>,
    /// The print report's lines.
    pub report: Vec<String>,
}
