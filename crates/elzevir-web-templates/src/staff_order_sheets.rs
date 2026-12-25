// SPDX-License-Identifier: GPL-3.0-or-later
//! The spreadsheets of baskets on staff pages
//! (docs/specs/acquisitions/order-sheets.md, items 7 to 9): the form that writes one, and
//! the library's column models.

use askama::Template;

use crate::{BasketChoice, I18n, Notice};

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
