// SPDX-License-Identifier: GPL-3.0-or-later
//! What the desks did without the server: sending its file, and deciding what waits
//! (docs/specs/circulation/offline.md, items 29 to 33).

use askama::Template;

use crate::{BarBranch, DeskOption, I18n, Notice, PastImportProgress};

/// A line that waits, in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineWaitingRow {
    /// Its page.
    pub href: String,
    /// When it was done.
    pub when: String,
    /// Checkout, return or payment.
    pub act: String,
    /// The card in the file, when it has one.
    pub card: String,
    /// The barcode, or how much was paid.
    pub what: String,
    /// Why it waits, a sentence each.
    pub waits: Vec<String>,
}

/// A file, in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineFileRow {
    /// Its page.
    pub href: String,
    /// Its number.
    pub number: i64,
    /// Who sent it and when.
    pub sent: String,
    /// Where the desk was.
    pub branch: String,
    /// How many lines were read.
    pub read: u64,
    /// What became of them.
    pub state: String,
}

/// A page of a list, with the ones beside it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfflineTurn {
    /// The page before.
    pub previous_url: Option<String>,
    /// The page after.
    pub next_url: Option<String>,
}

/// The first page: sending a file, what waits, and the files.
#[derive(Template)]
#[template(path = "staff_offline.html")]
pub struct OfflinePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What was just done, or why a file was refused.
    pub notice: Option<Notice>,
    /// The branches where the desk may have been; none when the account works at none.
    pub branches: Vec<BarBranch>,
    /// Whether the list offers every branch.
    pub every: bool,
    /// The branches the list offers.
    pub at: Vec<DeskOption>,
    /// How many lines wait.
    pub status: String,
    /// The ones of this page.
    pub rows: Vec<OfflineWaitingRow>,
    /// The pages beside it.
    pub turn: OfflineTurn,
    /// How many files there are.
    pub files_status: String,
    /// The ones of this page.
    pub files: Vec<OfflineFileRow>,
    /// The pages beside it.
    pub files_turn: OfflineTurn,
}

/// What a file says, before anything is written (item 29).
#[derive(Template)]
#[template(path = "staff_offline_preview.html")]
pub struct OfflinePreview<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Which file read is confirmed.
    pub token: &'a str,
    /// Where the desk was.
    pub branch: String,
    /// What was read, a line for each count.
    pub counts: Vec<String>,
    /// Whether there is anything to record.
    pub confirms: bool,
    /// How many lines could not be read.
    pub unread_status: Option<String>,
    /// Those lines: the number of each, and what is wrong.
    pub unread: Vec<(u64, String)>,
}

/// A line of a file, with what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineDoneRow {
    /// Its page, while it waits.
    pub href: Option<String>,
    /// When it was done.
    pub when: String,
    /// Checkout, return or payment.
    pub act: String,
    /// The barcode, or how much was paid.
    pub what: String,
    /// The page of the Item, when the operator opens it.
    pub item_url: Option<String>,
    /// The patron's record, when the operator opens it.
    pub patron_url: Option<String>,
    /// Where the line is.
    pub state: String,
    /// The rules it went past, why it waits, or why and by whom it was closed.
    pub details: Vec<String>,
}

/// The page of a file (item 31).
#[derive(Template)]
#[template(path = "staff_offline_file.html")]
pub struct OfflineFilePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// This page.
    pub url: String,
    /// "File 12".
    pub title: String,
    /// What was just done.
    pub notice: Option<Notice>,
    /// Who sent it, when, and from which branch.
    pub from: Vec<String>,
    /// How many lines it brought, and what became of them.
    pub counts: Vec<String>,
    /// How far the applying is, while it goes on.
    pub progress: Option<PastImportProgress>,
    /// How many lines nobody looked at, when the applying stopped.
    pub stopped: Option<String>,
    /// How many new lines there are, and in which order.
    pub total: String,
    /// The new lines of this page.
    pub rows: Vec<OfflineDoneRow>,
    /// The pages beside it.
    pub turn: OfflineTurn,
}

/// A value of a line, or what the library knows about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineFact {
    /// What it is.
    pub label: String,
    /// The value.
    pub value: String,
    /// Its page, when the operator opens it.
    pub url: Option<String>,
}

/// A field that a person may put right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineField {
    /// What it holds.
    pub value: String,
    /// Whether it is what is wrong.
    pub wrong: bool,
}

/// A reason that a person may go past.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineAccept {
    /// Its name.
    pub key: &'static str,
    /// What the person agrees to.
    pub label: String,
    /// Whether it was ticked.
    pub ticked: bool,
}

/// What a person may decide about a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineDecision {
    /// The card, when the act has one.
    pub card: Option<OfflineField>,
    /// The barcode, when the act has one.
    pub barcode: Option<OfflineField>,
    /// The reasons that may be gone past.
    pub accepts: Vec<OfflineAccept>,
    /// The reason typed to close it without applying.
    pub reason: String,
    /// Whether that reason was refused.
    pub reason_wrong: bool,
}

impl OfflineDecision {
    /// Whether the card or the barcode is what is wrong, which is where the focus starts.
    #[must_use]
    pub fn has_wrong_field(&self) -> bool {
        [&self.card, &self.barcode]
            .into_iter()
            .flatten()
            .any(|field| field.wrong)
    }
}

/// The page of a line (item 32).
#[derive(Template)]
#[template(path = "staff_offline_line.html")]
pub struct OfflineLinePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// This page.
    pub url: String,
    /// The page of its file.
    pub file_url: String,
    /// The list of what waits.
    pub list_url: &'a str,
    /// "Checkout of 7 December, 10:30".
    pub title: String,
    /// What was just done, or why it still waits.
    pub notice: Option<Notice>,
    /// What the desk wrote.
    pub wrote: Vec<OfflineFact>,
    /// Why it waits, or what became of it.
    pub why: Vec<String>,
    /// What the library knows now.
    pub now: Vec<OfflineFact>,
    /// What may be decided, while it waits.
    pub decision: Option<OfflineDecision>,
}
