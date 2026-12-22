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
}
