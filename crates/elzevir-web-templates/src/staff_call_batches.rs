// SPDX-License-Identifier: GPL-3.0-or-later
//! The change of many call numbers: the review, the list of the batches and one batch
//! (docs/specs/catalog/call-number.md, section 45).

use askama::Template;

use crate::I18n;

/// What the Items picked would get from their profiles.
#[derive(Template)]
#[template(path = "staff_call_review.html")]
pub struct StaffCallReview<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Whether the list of the comparison holds Item numbers rather than barcodes.
    pub numbers: bool,
    /// The list of the comparison, to go back to it.
    pub list: String,
    /// The profile chosen, or empty for the one each Item takes.
    pub profile: String,
    /// The result the comparison showed.
    pub show: String,
    /// The Items picked.
    pub picked: Vec<i64>,
    /// Why nothing was reviewed or changed, in words.
    pub refused: Option<String>,
    /// Whether the Items were read.
    pub reviewed: bool,
    /// How many of the picked are deleted.
    pub gone: u64,
    /// The Items that change.
    pub changes: Vec<CallReviewRow>,
    /// The Items left as they are.
    pub left: Vec<CallReviewRow>,
    /// The mark of what the page shows, sent back to confirm it.
    pub seen: String,
    /// The mark of the profiles and author tables read.
    pub pin: String,
}

/// One Item of the review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallReviewRow {
    /// Its barcode, or its number after `#`.
    pub barcode: String,
    /// The title of its record.
    pub title: String,
    /// Its home branch.
    pub branch: String,
    /// The number it has.
    pub before: String,
    /// The number of the profile, or empty when it gives none.
    pub after: String,
    /// Why it is left as it is.
    pub reason: String,
}

/// The batches, the latest first.
#[derive(Template)]
#[template(path = "staff_call_batches.html")]
pub struct StaffCallBatches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many there are, in words.
    pub summary: String,
    /// The batches of the page.
    pub rows: Vec<CallBatchLine>,
    /// Address of the page before.
    pub previous_url: Option<String>,
    /// Address of the next page.
    pub next_url: Option<String>,
}

/// One batch of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallBatchLine {
    /// Its number.
    pub id: i64,
    /// When and by whom.
    pub about: String,
    /// "40 of 42 items changed".
    pub state: String,
}

/// One batch, its Items and its undoing.
#[derive(Template)]
#[template(path = "staff_call_batch.html")]
pub struct StaffCallBatch<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The batch.
    pub batch: CallBatchLine,
    /// What was just done, or why it was not.
    pub notice: Option<crate::Notice>,
    /// When and by whom it was undone.
    pub undone: Option<String>,
    /// How many Items the batch left as they were, in words.
    pub left: Option<String>,
    /// How many stay as they are when it is undone, in words.
    pub stay: Option<String>,
    /// Where the labels it left to replace are, and how many, in words.
    pub labels: Option<(String, String)>,
    /// How many get their number back when it is undone; zero shows no button.
    pub to_undo: u64,
    /// The Items of the page.
    pub rows: Vec<CallBatchItemRow>,
    /// Address of the page before.
    pub previous_url: Option<String>,
    /// Address of the next page.
    pub next_url: Option<String>,
    /// The mark of the profiles and author tables reviewed.
    pub pin: String,
}

/// One Item of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallBatchItemRow {
    /// Its barcode, or its number after `#`.
    pub barcode: String,
    /// The title of its record.
    pub title: String,
    /// The number it had.
    pub before: String,
    /// The number reviewed.
    pub after: String,
    /// What became of it, in words.
    pub fate: String,
    /// Whether the batch left it as it was.
    pub left: bool,
}
