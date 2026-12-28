// SPDX-License-Identifier: GPL-3.0-or-later
//! The partner libraries (docs/specs/circulation/interlibrary-loan.md, items 5 to 12).

use askama::Template;

use crate::{I18n, Notice};

/// A partner in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartnerRow {
    /// Its page.
    pub href: String,
    /// Its name.
    pub name: String,
    /// The symbol other libraries know it by.
    pub code: String,
    /// What it supplies, in words.
    pub supplies: String,
    /// Its e-mail address.
    pub email: String,
    /// Whether it is in use, in words.
    pub state: String,
}

/// The list of partners.
#[derive(Template)]
#[template(path = "staff_partners.html")]
pub struct PartnersPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was just done.
    pub notice: Option<Notice>,
    /// The words asked for.
    pub asked: String,
    /// How many partners there are.
    pub total: String,
    /// Those of the page.
    pub rows: Vec<PartnerRow>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// What is typed of a partner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartnerTyped {
    /// The name.
    pub name: String,
    /// The code.
    pub code: String,
    /// Who answers there.
    pub contact: String,
    /// The e-mail address.
    pub email: String,
    /// The telephone number.
    pub phone: String,
    /// Where a book is sent back to.
    pub address: String,
    /// Whether it lends us books.
    pub lends_books: bool,
    /// Whether it sends us copies.
    pub sends_copies: bool,
    /// For how many days it lends.
    pub loan_days: String,
    /// For how many days we lend to it.
    pub borrow_days: String,
    /// A note for the staff.
    pub note: String,
    /// Whether it is in use.
    pub in_use: bool,
}

/// A partner, or the form of a new one.
#[derive(Template)]
#[template(path = "staff_partner.html")]
pub struct PartnerPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// Its name; `None` for a new one.
    pub title: Option<String>,
    /// The version read.
    pub row_version: i64,
    /// Whether it is kept without an e-mail address.
    pub no_email: bool,
    /// The form.
    pub typed: PartnerTyped,
    /// Most days of loan.
    pub most_days: u16,
    /// The page of its system; `None` for a new one.
    pub system: Option<String>,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}
