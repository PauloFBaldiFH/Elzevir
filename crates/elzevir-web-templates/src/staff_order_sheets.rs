// SPDX-License-Identifier: GPL-3.0-or-later
//! The spreadsheets of baskets on staff pages
//! (docs/specs/acquisitions/order-sheets.md, items 7 to 17): the form that writes one, the
//! library's column models, and the page that brings one back.

use askama::Template;

use crate::{BasketChoice, FundGroup, I18n, Notice, OrderLineItems};

/// The form on a basket's or a closed group's page (item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderSheetChoice {
    /// Where the file is.
    pub action: String,
    /// The library's models; the standard columns come before them.
    pub models: Vec<BasketChoice>,
    /// The kinds of file; the model's own comes before them.
    pub formats: Vec<BasketChoice>,
    /// Whether the operator keeps the models.
    pub keeps_models: bool,
    /// Where the sheet comes back, for a basket whose lines the operator changes.
    pub back: Option<String>,
}

/// One model of the library's list (item 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetModelRow {
    /// Where its page is.
    pub href: String,
    /// Its name.
    pub name: String,
    /// Its kind of file, in words.
    pub format: String,
    /// How many columns it has.
    pub columns: usize,
}

/// The library's column models (item 8).
#[derive(Template)]
#[template(path = "staff_sheet_models.html")]
pub struct StaffSheetModels<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session, for the staff bar.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The models, by name.
    pub models: Vec<SheetModelRow>,
}

/// One column of a model's form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetColumnField {
    /// The name it is kept by.
    pub name: &'static str,
    /// The interface's heading.
    pub label: String,
    /// The place it takes, as typed; empty when left out.
    pub position: String,
    /// The library's own heading, as typed.
    pub heading: String,
    /// Whether it was refused.
    pub refused: bool,
}

/// The form of a new model or a stored one (item 8).
#[derive(Template)]
#[template(path = "staff_sheet_model.html")]
pub struct StaffSheetModel<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The page's heading.
    pub title: String,
    /// Where the form posts.
    pub action: String,
    /// Where deleting posts; `None` for a new model.
    pub delete: Option<String>,
    /// The version read, for a stored model.
    pub row_version: i64,
    /// Why the last change was refused.
    pub notices: Vec<Notice>,
    /// The name, as typed.
    pub name: String,
    /// Whether the name was refused.
    pub name_refused: bool,
    /// The kinds of file.
    pub formats: Vec<BasketChoice>,
    /// Every column.
    pub columns: Vec<SheetColumnField>,
    /// Whether the form holds something not saved yet.
    pub unsaved: bool,
}

/// A value a returned sheet changes (item 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnedChange {
    /// The column's name.
    pub column: String,
    /// What the line has.
    pub before: String,
    /// What it takes.
    pub after: String,
}

/// A row of the preview (item 16).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReturnedRowView {
    /// Its number in the file.
    pub number: u64,
    /// The title it is about; empty when nobody knows.
    pub title: String,
    /// What it does, in words.
    pub what: String,
    /// The fund, copies and price of a new line.
    pub terms: Option<String>,
    /// The values it changes.
    pub changes: Vec<ReturnedChange>,
    /// The columns whose other value is not written.
    pub note: Option<String>,
    /// What it probably repeats.
    pub warning: Option<String>,
    /// Why it writes nothing.
    pub problem: Option<String>,
    /// Whether it has a box.
    pub offered: bool,
    /// Whether its box starts ticked.
    pub ticked: bool,
    /// Whether it makes more Items when the basket makes them on ordering.
    pub more_copies: bool,
}

/// A line the file no longer has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnedMissing {
    /// The line.
    pub line: i64,
    /// Its title.
    pub title: String,
}

/// What a returned sheet would do (item 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnedPreview {
    /// The sheet as read, sent again with the boxes.
    pub sheet: String,
    /// The lines the preview knows, with their versions.
    pub seen: String,
    /// How many rows change nothing, said.
    pub same: Option<String>,
    /// The headings nobody recognizes.
    pub unread: Option<String>,
    /// Whether the file has no column of line numbers.
    pub unnumbered: bool,
    /// The rows that do something, or that cannot.
    pub rows: Vec<ReturnedRowView>,
    /// The lines without a row.
    pub missing: Vec<ReturnedMissing>,
    /// The funds for new lines whose row names none; empty when every one names its own.
    pub funds: Vec<FundGroup>,
    /// The fields of the Items made now, when any are.
    pub items: Option<OrderLineItems>,
}

impl ReturnedPreview {
    /// Whether there is anything to confirm.
    #[must_use]
    pub fn offers(&self) -> bool {
        !self.missing.is_empty() || self.rows.iter().any(|row| row.offered)
    }
}

/// What the writing did (item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnedResult {
    /// How many lines were changed, added and taken out, said.
    pub summary: String,
    /// Each row left out, and why.
    pub left: Vec<String>,
}

/// The page that brings a basket's spreadsheet back (items 10 to 17).
#[derive(Template)]
#[template(path = "staff_order_sheet_return.html")]
pub struct StaffOrderSheetReturn<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The basket's name.
    pub basket: String,
    /// The basket's page.
    pub basket_page: String,
    /// The page itself.
    pub action: String,
    /// The library's models, by whose headings a file may be read.
    pub models: Vec<BasketChoice>,
    /// Why the file was not read.
    pub refused: Option<String>,
    /// What the file would do.
    pub preview: Option<ReturnedPreview>,
    /// What was written.
    pub result: Option<ReturnedResult>,
}
