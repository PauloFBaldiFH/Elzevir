// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron says they already returned (docs/specs/circulation/return-claims.md, items
//! 22 to 26).

use askama::Template;

use crate::{I18n, Notice};

/// The page of a patron's claims.
#[derive(Template)]
#[template(path = "staff_return_claims.html")]
pub struct StaffReturnClaims<'a> {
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
    /// How many claims count, when any.
    pub total: Option<String>,
    /// After how many days a claim is given up by itself, when the library chose a term.
    pub term: Option<String>,
    /// The claims, newest first.
    pub claims: Vec<ReturnClaimRow>,
    /// The lost statuses an Item given up may get: number and name.
    pub statuses: Vec<(i64, String)>,
    /// Whether each claim says if it charges for the loss.
    pub asks_charge: bool,
    /// What the library chose about charging, when the form does not ask.
    pub charge_chosen: Option<String>,
    /// Whether some loan has a charge for its loss that a claim may give back.
    pub gives_back: bool,
    /// The loans that may be claimed.
    pub loans: Vec<ClaimableRow>,
    /// What was typed in a form that was refused, or the loan the operator came from.
    pub typed: ClaimTyped,
}

/// One claim as shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnClaimRow {
    /// Its id.
    pub id: i64,
    /// The Item's id.
    pub item: i64,
    /// The book, or that it was deleted.
    pub book: String,
    /// The book in the catalogue, when it has a barcode.
    pub catalog_url: Option<String>,
    /// When it was made, and what happened to it.
    pub lines: Vec<String>,
    /// What the staff wrote.
    pub note: Option<String>,
    /// What may still be done.
    pub actions: ClaimActions,
}

/// What may be done about a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimActions {
    /// It is open: the book may be given up, and a claim made by mistake withdrawn while the
    /// loan is open.
    Open {
        /// Whether it may be withdrawn.
        withdraw: bool,
    },
    /// The book was found: the staff may say the patron brought it.
    Found,
    /// Nothing.
    None,
}

/// A loan that may be claimed, as offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimableRow {
    /// Its Item.
    pub item: i64,
    /// The book and when it is due.
    pub text: String,
}

/// The form of a new claim, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaimTyped {
    /// The Item of the chosen loan.
    pub item: Option<i64>,
    /// The note.
    pub note: String,
    /// Whether the patron is charged.
    pub charge: bool,
    /// Whether an earlier charge is given back.
    pub give_back: bool,
}
