// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements that a patron owes nothing (docs/specs/circulation/discharge.md).

use askama::Template;

use crate::{I18n, Notice};

/// The page of a patron's statements.
#[derive(Template)]
#[template(path = "staff_discharges.html")]
pub struct StaffDischarges<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The patron's id.
    pub id: i64,
    /// The patron's name.
    pub name: String,
    /// What the last change did, or why it was refused.
    pub notices: Vec<Notice>,
    /// Whether the focus goes to the paper of the newest statement, issued just now.
    pub issued_now: bool,
    /// Whether the library issues statements (item 11).
    pub offered: bool,
    /// Who closed the record and when, while a closing is in force (item 16).
    pub closed: Option<String>,
    /// Whether the operator issues them (item 10).
    pub issues: bool,
    /// Whether the operator reverses them (item 17).
    pub reverses: bool,
    /// What stops one, everything together (item 1).
    pub stopped: Vec<StoppedBy>,
    /// What the staff are told before issuing (item 5).
    pub warnings: Vec<String>,
    /// What the closing changes on this record (items 13 to 15).
    pub closing: Vec<String>,
    /// The reason typed in a reversal that was refused, with its statement.
    pub reversing: Option<(i64, String)>,
    /// The statements issued, newest first.
    pub issued: Vec<DischargeRow>,
    /// Whether the papers can be printed.
    pub prints: bool,
}

/// One thing that stops a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoppedBy {
    /// What it is, with its number or amount.
    pub text: String,
    /// The books, or the credit that may pay the debt.
    pub details: Vec<String>,
    /// Where it is solved.
    pub url: String,
    /// The text of that link.
    pub link: String,
}

/// A statement issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DischargeRow {
    /// Its id.
    pub id: i64,
    /// Its kind.
    pub kind: String,
    /// The day it was issued.
    pub issued: String,
    /// The branch and the account that issued it, while they exist.
    pub place: String,
    /// Its code, or that it has none.
    pub code: String,
    /// Who reversed it, when and why.
    pub reversed: Option<String>,
    /// What reversing it does, in words.
    pub reversal: String,
}
