// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of sheets and printer adjustments for labels and patron cards
//! (docs/specs/catalog/labels.md, items 21 to 25).

use askama::Template;

use crate::{I18n, Notice};

/// One tab of the labels and cards pages (item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintTab {
    /// Where it opens.
    pub url: &'static str,
    /// Its name, as shown.
    pub label: String,
    /// Whether it is the page shown.
    pub current: bool,
}

/// A choice of a select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintChoice {
    /// The value sent.
    pub value: String,
    /// The label shown.
    pub label: String,
    /// Whether it is chosen.
    pub selected: bool,
}

/// One printer adjustment in the list (item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdjustmentRow {
    /// Where its form opens.
    pub url: String,
    /// Its name.
    pub name: String,
    /// Its tray note, if any.
    pub tray: Option<String>,
    /// Its four lengths in its unit, as shown.
    pub summary: String,
    /// Whether it is retired.
    pub retired: bool,
    /// How many sheets name it, as shown.
    pub uses: String,
}

/// One length of the adjustment form, with the sentence that says which way it moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LengthInput {
    /// The field's name.
    pub name: &'static str,
    /// Its label.
    pub label: String,
    /// Which way a positive value moves the labels (item 24).
    pub hint: String,
    /// The value as typed or stored.
    pub value: String,
    /// The refusal of this field, if any.
    pub error: Option<String>,
    /// The keyboard a phone offers: `decimal` for lengths, `numeric` for counts.
    pub inputmode: &'static str,
}

/// A group of fields of the sheet form: Page, Labels or Spacing (item 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LengthGroup {
    /// Its legend.
    pub legend: String,
    /// Its fields.
    pub inputs: Vec<LengthInput>,
}

/// One sheet in the list (item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetRow {
    /// Where its form opens.
    pub url: String,
    /// Its name, or the factory name in the reader's language.
    pub name: String,
    /// Labels or cards, as shown.
    pub kind: String,
    /// Page, grid and label size in its unit, as shown.
    pub summary: String,
    /// Whether it is retired.
    pub retired: bool,
    /// How many records use it, as shown.
    pub uses: String,
}

/// The form of one sheet, with its preview (item 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetForm {
    /// Where the form posts.
    pub action: String,
    /// The sheet's version; `None` for a new one.
    pub row_version: Option<i64>,
    /// The kinds to choose from, for a new sheet; `None` once the kind is fixed.
    pub kinds: Option<Vec<PrintChoice>>,
    /// The fixed kind, as shown.
    pub kind: String,
    /// The name as typed.
    pub name: String,
    /// The factory name, shown while the name is empty.
    pub factory_name: Option<String>,
    /// The refusal of the name, if any.
    pub name_error: Option<String>,
    /// The description as typed.
    pub description: String,
    /// The refusal of the description, if any.
    pub description_error: Option<String>,
    /// The display units, one chosen.
    pub units: Vec<PrintChoice>,
    /// The unit the lengths are written in.
    pub typed_in: &'static str,
    /// The page sizes, one chosen (item 14).
    pub page_sizes: Vec<PrintChoice>,
    /// Page, Labels and Spacing.
    pub groups: Vec<LengthGroup>,
    /// The default printer adjustment: none, or one in use (or the sheet's own).
    pub adjustments: Vec<PrintChoice>,
    /// The refusal of the default adjustment, if any.
    pub adjustment_error: Option<String>,
    /// The adjustments the preview can apply, one chosen.
    pub preview_adjustments: Vec<PrintChoice>,
    /// The preview's SVG, built by the server from numbers alone; `None` while the fields
    /// are refused.
    pub preview: Option<String>,
    /// Warnings of a grid that ends past the page (item 12, case 5).
    pub warnings: Vec<String>,
    /// Whether it is retired; `None` for a new one.
    pub retired: Option<bool>,
    /// How many records use it, as shown.
    pub uses: Option<String>,
    /// Whether the second click of a delete is asked for (item 22).
    pub confirm_delete: bool,
}

/// The list of sheets (item 22).
#[derive(Template)]
#[template(path = "staff_print_sheets.html")]
pub struct StaffPrintSheets<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The tabs of the labels and cards pages.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The sheets, labels first.
    pub rows: Vec<SheetRow>,
}

/// The page of one sheet, new or stored (item 23).
#[derive(Template)]
#[template(path = "staff_print_sheet.html")]
pub struct StaffPrintSheet<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The page's title.
    pub title: String,
    /// The form.
    pub form: SheetForm,
}

/// The form of one printer adjustment (item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdjustmentForm {
    /// Where the form posts.
    pub action: String,
    /// The adjustment's version; `None` for a new one.
    pub row_version: Option<i64>,
    /// The name as typed.
    pub name: String,
    /// The refusal of the name, if any.
    pub name_error: Option<String>,
    /// The tray note as typed.
    pub tray: String,
    /// The refusal of the tray note, if any.
    pub tray_error: Option<String>,
    /// The display units, one chosen.
    pub units: Vec<PrintChoice>,
    /// The unit the lengths are written in, sent back so a changed unit reads them right.
    pub typed_in: &'static str,
    /// The four lengths.
    pub lengths: Vec<LengthInput>,
    /// Whether it is retired; `None` for a new one.
    pub retired: Option<bool>,
    /// How many sheets name it, as shown; deleting is refused while any does.
    pub uses: Option<String>,
    /// Whether the second click of a delete is asked for (item 22).
    pub confirm_delete: bool,
}

/// The list of printer adjustments (item 22).
#[derive(Template)]
#[template(path = "staff_print_adjustments.html")]
pub struct StaffPrintAdjustments<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The tabs of the labels and cards pages.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The adjustments, by name.
    pub rows: Vec<AdjustmentRow>,
}

/// The page of one printer adjustment, new or stored (item 24).
#[derive(Template)]
#[template(path = "staff_print_adjustment.html")]
pub struct StaffPrintAdjustment<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The page's title.
    pub title: String,
    /// The form.
    pub form: AdjustmentForm,
}
