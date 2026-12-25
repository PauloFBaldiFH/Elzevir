// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons' requests for the statement that they owe nothing
//! (docs/specs/circulation/discharge.md, item 21a).

use askama::Template;

use crate::I18n;

/// The list of the requests that wait.
#[derive(Template)]
#[template(path = "staff_discharge_requests.html")]
pub struct StaffDischargeRequests<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the statements of a class are issued.
    pub class_url: &'static str,
    /// "Requests 1 to 50 of 120", or that none waits.
    pub status: String,
    /// The requests of this page, oldest first.
    pub rows: Vec<DischargeRequestRow>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// A request that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DischargeRequestRow {
    /// Where it is answered.
    pub url: String,
    /// The patron's name.
    pub name: String,
    /// The card number.
    pub cardnumber: String,
    /// The kind asked for.
    pub kind: String,
    /// Who asked and when.
    pub asked: String,
    /// What stops it now; empty when it can be issued.
    pub stopped: String,
}
