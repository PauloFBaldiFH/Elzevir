// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of the notes patrons write about their loans
//! (docs/specs/circulation/loan-notes.md).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// `GET /conta/emprestimos/{item}/nota`: the patron's note about a loan of theirs.
#[derive(Template)]
#[template(path = "opac_loan_note.html")]
pub struct OpacLoanNote<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron's session.
    pub csrf: &'a str,
    /// Where the form posts.
    pub action: String,
    /// The Instance's title.
    pub title: String,
    /// The Item's barcode.
    pub barcode: String,
    /// The note as it stands, or as typed when it was refused.
    pub note: String,
    /// What a note is for, and how long it may be.
    pub hint: String,
    /// Why it was not saved, as shown.
    pub error: Option<String>,
}

/// `GET /equipe/circulacao/notas`: the staff's list.
#[derive(Template)]
#[template(path = "staff_loan_notes.html")]
pub struct StaffLoanNotes<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the staff session.
    pub csrf: &'a str,
    /// Where the forms go.
    pub path: &'static str,
    /// What was just done or refused.
    pub notice: Option<Notice>,
    /// The library takes no notes now.
    pub off: bool,
    /// The list has the seen notes as well.
    pub all: bool,
    /// Whether the list offers every branch at once.
    pub every: bool,
    /// The branches the list may be cut to, the one chosen marked.
    pub branches: Vec<DeskOption>,
    /// The branch chosen.
    pub branch: Option<i64>,
    /// The page shown.
    pub page: usize,
    /// How many notes there are.
    pub status: String,
    /// The notes of this page.
    pub rows: Vec<LoanNoteRow>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// A note of the staff's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoanNoteRow {
    /// What the form posts to mark it: the loan and the moment of the text shown.
    pub mark: String,
    /// The Instance's title.
    pub title: String,
    /// The Item's barcode.
    pub barcode: String,
    /// The Item's page, for who may open it.
    pub item_url: Option<String>,
    /// The note.
    pub note: String,
    /// The day it was written.
    pub day: String,
    /// The branch of the loan.
    pub branch: String,
    /// Who has the Item, with their record for who may open it; `None` once it came back.
    pub patron: Option<(String, Option<String>)>,
    /// Whether the staff marked it as seen.
    pub seen: bool,
}
