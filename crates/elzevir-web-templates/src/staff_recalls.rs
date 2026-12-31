// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking for a loan to be returned sooner, and the loans asked for
//! (docs/specs/circulation/recall.md).

use askama::Template;

use crate::{I18n, Notice};

/// The loans asked to be returned sooner.
#[derive(Template)]
#[template(path = "staff_recalls.html")]
pub struct StaffRecalls<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many there are.
    pub total: String,
    /// "1 to 50 of 120", when there is more than one page.
    pub range: Option<String>,
    /// The ones of this page, by due date.
    pub rows: Vec<OpenRecallRow>,
    /// The page before, if any.
    pub previous_url: Option<String>,
    /// The page after, if any.
    pub next_url: Option<String>,
}

/// A loan asked to be returned sooner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRecallRow {
    /// The page of the request.
    pub url: String,
    /// The title.
    pub title: String,
    /// The Item.
    pub barcode: String,
    /// When it is due.
    pub due: String,
    /// When it was due before.
    pub before: String,
    /// The day it was asked for.
    pub asked_on: String,
}

/// The request of one hold.
#[derive(Template)]
#[template(path = "staff_recall.html")]
pub struct StaffRecall<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// The page's own address.
    pub address: String,
    /// The title.
    pub title: String,
    /// The queue of the title; `None` when the hold is gone.
    pub queue_url: Option<String>,
    /// The list of requests.
    pub list_url: &'static str,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// What may be done.
    pub view: RecallView,
}

/// What the page of a request offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecallView {
    /// The loan may be asked for.
    Possible {
        /// The Item on loan.
        barcode: String,
        /// When it is due.
        due: String,
        /// When it will be due; `None` when it is due by then already.
        sooner: Option<String>,
        /// How many holds this one passes, as shown.
        passes: Option<String>,
        /// The loan, sent back.
        loan: i64,
        /// The due date it had on the page, sent back.
        due_shown: String,
    },
    /// It was asked for.
    Open {
        /// The Item on loan.
        barcode: String,
        /// When it is due.
        due: String,
        /// When it was due before, if that changed.
        before: Option<String>,
        /// The day it was asked for.
        asked_on: String,
    },
    /// Nothing: a notice says why.
    Nothing,
}
