// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own fields on baskets and invoices
//! (docs/specs/acquisitions/purchase-fields.md).

use askama::Template;

use crate::{BasketChoice, I18n, Notice};

/// One field in the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseFieldRow {
    /// The field's page.
    pub href: String,
    /// Its name.
    pub name: String,
    /// What it holds, in words.
    pub kind: String,
    /// Whether it takes more than one value.
    pub repeatable: bool,
    /// Whether purchases are found by it.
    pub searchable: bool,
    /// How many purchases fill it.
    pub used: u32,
}

/// The fields of baskets, or those of invoices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseFieldSection {
    /// The section's heading.
    pub title: String,
    /// The place's name, for the heading's anchor.
    pub place: &'static str,
    /// Where a new one is made.
    pub new: String,
    /// The fields, by name.
    pub rows: Vec<PurchaseFieldRow>,
}

/// The registry of the fields.
#[derive(Template)]
#[template(path = "staff_purchase_fields.html")]
pub struct StaffPurchaseFields<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The places whose fields the person changes.
    pub sections: Vec<PurchaseFieldSection>,
}

/// The page of one field, or of a new one.
#[derive(Template)]
#[template(path = "staff_purchase_field.html")]
pub struct StaffPurchaseField<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The field's name, or that it is new.
    pub title: String,
    /// The place's name, posted with a new field.
    pub place: &'static str,
    /// The place in words.
    pub place_text: String,
    /// Where the form posts.
    pub action: String,
    /// Why the last change was refused.
    pub notice: Option<Notice>,
    /// The version read.
    pub row_version: i64,
    /// The name, as typed.
    pub name: String,
    /// The box that was refused: `name`, or `new_options` for any of the options.
    pub refused: Option<&'static str>,
    /// The kinds to choose.
    pub kinds: Vec<BasketChoice>,
    /// Whether it takes more than one value.
    pub repeatable: bool,
    /// Whether purchases are found by it.
    pub searchable: bool,
    /// The options there are, with their numbers.
    pub options: Vec<(i64, String)>,
    /// The new options typed, one a line.
    pub new_options: String,
    /// Where deleting posts; none for a new field.
    pub delete: Option<String>,
    /// How many purchases fill it.
    pub used: u32,
}

/// One box of a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldBox {
    /// What it holds.
    pub value: String,
    /// The options to choose, for a list.
    pub choices: Vec<BasketChoice>,
}

/// One field to fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilledField {
    /// The field's name.
    pub name: String,
    /// The name of its boxes in the form.
    pub input: String,
    /// `text`, `date` or `list`.
    pub kind: &'static str,
    /// Its boxes, one more than its values when it is repeatable.
    pub boxes: Vec<FieldBox>,
    /// Whether what was typed was refused.
    pub refused: bool,
}

/// The page that fills the fields of one basket or invoice.
#[derive(Template)]
#[template(path = "staff_purchase_filling.html")]
pub struct StaffPurchaseFilling<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The words of the way back.
    pub back: String,
    /// The page of the basket or invoice.
    pub page: String,
    /// Where the form posts.
    pub action: String,
    /// The version read.
    pub row_version: i64,
    /// Why the last filling was refused.
    pub notice: Option<Notice>,
    /// The fields, by name.
    pub fields: Vec<FilledField>,
}
