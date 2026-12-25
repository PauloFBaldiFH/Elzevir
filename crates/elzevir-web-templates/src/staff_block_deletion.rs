// SPDX-License-Identifier: GPL-3.0-or-later
//! The dialog that deletes a block of the canvas (docs/specs/catalog/record-bin.md,
//! items 24 to 30).

use askama::Template;

use crate::I18n;

/// The preview: what goes, what stands in the way, and the question about the blocks left
/// empty above.
#[derive(Template)]
#[template(path = "staff_block_deletion.html")]
pub struct BlockDeletionDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the deletion is sent, and the preview read again.
    pub endpoint: String,
    /// The versions read, as JSON, sent back with the command.
    pub read: String,
    /// Whether Items go too.
    pub with_items: bool,
    /// The dialog's title, by kind of block.
    pub heading: String,
    /// The title of the block.
    pub title: String,
    /// Its number, as the canvas writes it.
    pub number: String,
    /// Why the dialog is read again, when it is.
    pub notice: Option<String>,
    /// What goes to the bin, one line each.
    pub going: Vec<String>,
    /// What the deletion does besides: holds cancelled, places in lists.
    pub also: Vec<String>,
    /// Why the deletion is not offered, when no obstacle says it: too many, or no
    /// permission for the Items.
    pub withheld: Option<String>,
    /// How many obstacles there are, as a sentence.
    pub obstacles_text: String,
    /// The first obstacles.
    pub obstacles: Vec<ObstacleLine>,
    /// How many more there are, as a sentence.
    pub more: Option<String>,
    /// The question about the blocks left empty above.
    pub question: Option<EmptiedQuestion>,
}

impl BlockDeletionDialog<'_> {
    /// Whether the deletion is offered.
    #[must_use]
    pub const fn offered(&self) -> bool {
        self.obstacles.is_empty() && self.withheld.is_none()
    }
}

/// One thing that stands in the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObstacleLine {
    /// The block kept, and its Item when that is what is kept.
    pub what: String,
    /// Why.
    pub reason: String,
    /// The other block, when the reason is one.
    pub other: Option<String>,
    /// Where it is solved, with the name of the link.
    pub link: Option<(String, String)>,
}

/// "What becomes of the Work?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptiedQuestion {
    /// The question.
    pub legend: String,
    /// The answers.
    pub answers: Vec<EmptiedAnswer>,
    /// Why an answer is disabled.
    pub why: Option<String>,
}

/// One answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptiedAnswer {
    /// The value the command takes.
    pub value: &'static str,
    /// The text.
    pub label: String,
    /// Whether it cannot be chosen.
    pub disabled: bool,
}

/// What the dialog says once it is done, or when the block is no longer there.
#[derive(Template)]
#[template(path = "staff_block_deleted.html")]
pub struct BlockDeletedDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The dialog's title.
    pub heading: String,
    /// What happened, one line each.
    pub lines: Vec<String>,
    /// Where to go from here, with the name of the link.
    pub link: Option<(String, String)>,
}

/// The families of a selection that stay (item 32).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptFamilies {
    /// How many, as a sentence.
    pub heading: String,
    /// The first ones.
    pub families: Vec<KeptFamily>,
    /// How many more there are, as a sentence.
    pub more: Option<String>,
}

/// A family that stays, with its first reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptFamily {
    /// Its title.
    pub title: String,
    /// The block or Item kept, when it is not the family's own title.
    pub what: Option<String>,
    /// Why.
    pub reason: String,
    /// The other block, when the reason is one.
    pub other: Option<String>,
    /// How many more reasons it has, as a sentence.
    pub more: Option<String>,
    /// Where it is solved, with the name of the link.
    pub link: Option<(String, String)>,
}

/// The preview of deleting a selection of families (item 32).
#[derive(Template)]
#[template(path = "staff_family_deletion.html")]
pub struct FamilyDeletionDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The families that go, as JSON, sent back with the command.
    pub families: String,
    /// The families that are not in the catalog any more, as JSON: they leave the selection.
    pub gone: String,
    /// How many they are, as a sentence.
    pub gone_text: Option<String>,
    /// What goes to the bin, one line each.
    pub going: Vec<String>,
    /// What the deletion does besides.
    pub also: Vec<String>,
    /// The families that stay.
    pub kept: KeptFamilies,
    /// The button that names the count, when something goes.
    pub confirm: Option<String>,
}

/// What became of the selection (item 34).
#[derive(Template)]
#[template(path = "staff_families_deleted.html")]
pub struct FamiliesDeletedDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The dialog's title.
    pub heading: String,
    /// The families that are not in the catalog any more, as JSON.
    pub gone: String,
    /// What happened, one line each.
    pub lines: Vec<String>,
    /// The families that stayed.
    pub kept: KeptFamilies,
}

/// The preview of deleting the records a report lists (item 34a).
#[derive(Template)]
#[template(path = "staff_record_deletion.html")]
pub struct RecordDeletionPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// Where it is confirmed.
    pub action: &'static str,
    /// The deletions, as JSON, sent back with the answer.
    pub records: String,
    /// How many are not in the catalog any more, as a sentence.
    pub gone: Option<String>,
    /// What goes to the bin, one line each.
    pub going: Vec<String>,
    /// What the deletion does besides.
    pub also: Vec<String>,
    /// The question about the blocks left empty above.
    pub question: Option<EmptiedQuestion>,
    /// The records that stay.
    pub kept: KeptFamilies,
    /// The button that names the count, when something goes.
    pub confirm: Option<String>,
}

/// What became of the records of a report (item 34a).
#[derive(Template)]
#[template(path = "staff_records_deleted.html")]
pub struct RecordsDeletedPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many went.
    pub heading: String,
    /// What happened, one line each.
    pub lines: Vec<String>,
    /// The records that stayed.
    pub kept: KeptFamilies,
}
