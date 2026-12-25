// SPDX-License-Identifier: GPL-3.0-or-later
//! The statement that the patron owes nothing, on their account, and the public page that
//! checks its code (docs/specs/circulation/discharge.md, items 21 to 23b).

use askama::Template;

use crate::{I18n, Notice};

/// The page of the account.
#[derive(Template)]
#[template(path = "opac_discharges.html")]
pub struct OpacDischarges<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What a form did, or why it was refused.
    pub notice: Option<Notice>,
    /// That the record was closed, while the closing holds.
    pub closed: Option<String>,
    /// The request that waits.
    pub waiting: Option<OpacDischargeWaiting>,
    /// The last request, declined, and the reason.
    pub declined: Option<(String, String)>,
    /// Whether the patron may ask now.
    pub asks: bool,
    /// What stops a request, when only that does.
    pub stopped: Vec<String>,
    /// The books on loan.
    pub loans: Vec<String>,
    /// The statements issued, newest first.
    pub issued: Vec<OpacDischargeRow>,
    /// Whether the papers can be printed.
    pub prints: bool,
}

/// The patron's request that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacDischargeWaiting {
    /// Its id.
    pub id: i64,
    /// The kind and the day.
    pub text: String,
}

/// A statement of the patron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacDischargeRow {
    /// Its id.
    pub id: i64,
    /// Its kind.
    pub kind: String,
    /// The day, and the branch while it exists.
    pub issued: String,
    /// Its code, or that it has none.
    pub code: String,
    /// That it no longer holds, and since when.
    pub reversed: Option<String>,
}

/// The public page that checks a code.
#[derive(Template)]
#[template(path = "opac_discharge_check.html")]
pub struct OpacDischargeCheck<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The code checked, as written on the paper.
    pub typed: String,
    /// The answer, once a code was sent.
    pub said: Option<DischargeAnswer>,
}

impl OpacDischargeCheck<'_> {
    /// Whether the code was confirmed: the focus then goes to the answer, and the field is
    /// left empty for the next one.
    fn confirmed(&self) -> bool {
        matches!(self.said, Some(DischargeAnswer::Confirmed { .. }))
    }
}

/// What the public page answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DischargeAnswer {
    /// The statement holds.
    Confirmed {
        /// The statement with its day.
        says: String,
        /// The patron's initials.
        initials: String,
        /// The branch that issued it, while it exists.
        branch: Option<String>,
    },
    /// It does not, with no reason given.
    NotConfirmed,
    /// Too many codes were not confirmed from this address.
    Wait {
        /// How long to wait.
        minutes: u64,
    },
}
