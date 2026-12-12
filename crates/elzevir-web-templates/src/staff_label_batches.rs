// SPDX-License-Identifier: GPL-3.0-or-later
//! The Batches tab of labels and cards and the screen of one batch
//! (docs/specs/catalog/labels.md, items 57 and 58).

use askama::Template;

use crate::{I18n, Notice, PrintChoice, PrintTab};

/// One batch in the list (item 58).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRow {
    /// The batch's screen.
    pub url: String,
    /// Its number.
    pub number: i64,
    /// Its description, empty when it has none.
    pub description: String,
    /// How many entries it holds, as a phrase.
    pub entries: String,
    /// The login of who changed it last.
    pub changed_by: String,
    /// When it last changed, in the library's time.
    pub changed: String,
}

/// One entry of a batch (item 57).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchEntryRow {
    /// The entry's number, sent when it is checked.
    pub entry: i64,
    /// Whether its box is checked.
    pub checked: bool,
    /// Its place in the batch, from 1.
    pub position: usize,
    /// The Instance's title.
    pub title: String,
    /// The call number.
    pub call_number: String,
    /// The barcode.
    pub barcode: String,
    /// The Item type's name.
    pub item_type: String,
    /// The home branch's name.
    pub branch: String,
}

/// What an addition by list did (item 55).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchAdded {
    /// How many entries were added, and how many Items were gone, as a phrase.
    pub summary: String,
    /// The lines no Item answers, as typed.
    pub not_found: Vec<String>,
    /// How many lines repeated one met before, as a phrase, when any did.
    pub repeated: Option<String>,
}

/// A link to one page of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchPageLink {
    /// Where it goes.
    pub url: String,
    /// The page's number, from 1.
    pub number: usize,
    /// Whether it is the page shown.
    pub current: bool,
}

/// The Batches tab (item 58).
#[derive(Template)]
#[template(path = "staff_label_batches.html")]
pub struct StaffLabelBatches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The filter typed.
    pub filter: String,
    /// Whether the library has any batch, filtered out or not.
    pub any: bool,
    /// The batches the filter keeps, newest first.
    pub rows: Vec<BatchRow>,
    /// The barcode last typed in "Label for one Item", when it did not print.
    pub one_barcode: String,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The printing defaults, when they could be read.
    pub defaults: Option<PrintDefaultsBox>,
}

/// The form of a new batch (item 58).
#[derive(Template)]
#[template(path = "staff_label_batch_new.html")]
pub struct StaffLabelBatchNew<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// Why the last try was refused.
    pub notices: Vec<Notice>,
    /// The description typed.
    pub description: String,
    /// The longest description, in characters.
    pub limit: usize,
}

/// The screen of one batch (item 57).
#[derive(Template)]
#[template(path = "staff_label_batch.html")]
pub struct StaffLabelBatch<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// "Batch 12".
    pub title: String,
    /// The batch's address, where its forms post.
    pub url: String,
    /// The description, as stored or as typed before a refusal.
    pub description: String,
    /// The longest description, in characters.
    pub limit: usize,
    /// Who created it and when, as a phrase.
    pub created: String,
    /// Who changed it last and when, as a phrase.
    pub changed: String,
    /// How many entries it holds, as a phrase.
    pub count: String,
    /// The entries of the page shown.
    pub entries: Vec<BatchEntryRow>,
    /// Links to every page, none when the batch fits on one.
    pub pages: Vec<BatchPageLink>,
    /// The page shown, from 1.
    pub page: usize,
    /// Whether the second click of a delete is asked for.
    pub confirm_delete: bool,
    /// The list box (item 55).
    pub list: String,
    /// Whether the list holds Item numbers.
    pub numbers: bool,
    /// What the last addition by list did.
    pub added: Option<BatchAdded>,
}

/// The short list of batches a way in offers its Items to (item 56).
#[derive(Template)]
#[template(path = "staff_label_batch_choose.html")]
pub struct StaffLabelBatchChoose<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// Why the Items cannot be added, or why the last try was refused.
    pub notices: Vec<Notice>,
    /// How many Items are offered, as a phrase.
    pub count: String,
    /// The Items, by number, in order.
    pub items: Vec<i64>,
    /// The batches, then a new one.
    pub choices: Vec<PrintChoice>,
    /// The description of a new batch.
    pub description: String,
    /// The longest description, in characters.
    pub limit: usize,
}

/// The printing defaults on the Batches tab (item 65).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintDefaultsBox {
    /// The default design's name.
    pub design: String,
    /// The default sheet's name.
    pub sheet: String,
    /// Whether the operator may change them (Labels and cards).
    pub editable: bool,
    /// The designs a default may name.
    pub designs: Vec<PrintChoice>,
    /// The labels sheets a default may name.
    pub sheets: Vec<PrintChoice>,
}
