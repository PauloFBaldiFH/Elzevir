// SPDX-License-Identifier: GPL-3.0-or-later
//! The item batches screen: a list of barcodes or Item numbers and its report
//! (docs/specs/catalog/item-batches.md, items 1 to 6), with the change and the deletion
//! of the Items it found.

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
    /// The change form under the report, when the list found Items.
    pub change: Option<ItemBatchChange>,
    /// What the change or the deletion did.
    pub result: Option<ItemBatchResult>,
    /// The deletion form under the report, for staff who may delete Items (item 22).
    pub deletion: Option<ItemBatchDelete>,
}

/// The deletion of the Items found (items 22 and 26): a first click asks, a second one,
/// which names the count, deletes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemBatchDelete {
    /// The Item numbers the report read, sent back with the deletion.
    pub items: Vec<i64>,
    /// How many lines the report did not find, for the result's counts.
    pub missing: usize,
    /// Whether this is the second click: the question is asked and the button deletes.
    pub confirming: bool,
    /// The question of the second click, naming the count.
    pub question: String,
    /// The button's words, naming the count.
    pub button: String,
    /// Whether the box "Also delete records left without Items" is offered: only to
    /// staff who catalogue as well (item 31).
    pub offers_records: bool,
    /// Whether that box is ticked.
    pub delete_empty: bool,
}

/// The change form (items 7 and 8).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemBatchChange {
    /// The Item numbers the report read, sent back with the change.
    pub items: Vec<i64>,
    /// How many lines the report did not find, for the result's counts.
    pub missing: usize,
    /// Whether the account changes only some fields (item 41).
    pub limited: bool,
    /// The fields chosen from a list.
    pub selects: Vec<BatchSelect>,
    /// The fields typed.
    pub texts: Vec<BatchText>,
    /// The public and the staff note (item 21).
    pub notes: Vec<BatchNote>,
    /// The statuses, offered only to staff with the circulation permission (item 17);
    /// they never offer "Clear", since 0 is a number like the others.
    pub statuses: Vec<BatchSelect>,
    /// Whether "Mark items returned" is offered (item 18), with the statuses.
    pub offers_returns: bool,
    /// Whether "Mark items returned" is ticked.
    pub returned: bool,
}

impl ItemBatchChange {
    /// Whether the form offers anything to change: a limited account without the back
    /// office of circulation may be left with nothing.
    #[must_use]
    pub const fn offers(&self) -> bool {
        self.offers_returns
            || !self.selects.is_empty()
            || !self.texts.is_empty()
            || !self.notes.is_empty()
    }
}

/// One option of a field chosen from a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchOption {
    /// The value sent.
    pub value: String,
    /// The name shown.
    pub name: String,
    /// Whether it is the one chosen.
    pub selected: bool,
}

/// A field chosen from a list: "No change", "Clear" when the field may be empty, or a
/// value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchSelect {
    /// The field's name in the form.
    pub name: &'static str,
    /// Its label.
    pub label: String,
    /// Whether "Clear" is offered.
    pub clears: bool,
    /// Whether "Clear" is the choice.
    pub cleared: bool,
    /// The values.
    pub options: Vec<BatchOption>,
}

/// A field typed, with its "Clear" box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchText {
    /// The field's name in the form; its box is `{name}-clear`.
    pub name: &'static str,
    /// Its label.
    pub label: String,
    /// `text` or `date`.
    pub kind: &'static str,
    /// The value typed.
    pub value: String,
    /// Whether "Clear" is ticked.
    pub cleared: bool,
}

/// A note: what to do with it, and the text (item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchNote {
    /// The field's name in the form; its choice is `{name}-mode`.
    pub name: &'static str,
    /// Its label.
    pub label: String,
    /// The label of its text box, for screen readers.
    pub text_label: String,
    /// The choice: empty for "No change", `set`, `append` or `clear`.
    pub mode: String,
    /// The text typed.
    pub value: String,
}

/// The result of a change (item 9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemBatchResult {
    /// The counts, in words.
    pub summary: String,
    /// Each Item, in the list's order.
    pub rows: Vec<BatchOutcomeRow>,
    /// The counts of the records left without Items, in words; empty when none was
    /// looked at (item 31).
    pub records_summary: String,
    /// Each record left without Items, deleted or kept, labelled by its title.
    pub records: Vec<BatchOutcomeRow>,
}

/// What happened to one Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchOutcomeRow {
    /// How a person finds it.
    pub label: String,
    /// `changed`, `unchanged`, `refused`, `gone`, `deleted` or, for a record, `kept`.
    pub kind: &'static str,
    /// The outcome's name.
    pub outcome: String,
    /// The fields changed or the reasons, in words.
    pub detail: String,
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
    /// The Items found, by number, offered to a label batch; empty when the operator
    /// cannot build batches (labels.md, item 56).
    pub label_items: Vec<i64>,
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
