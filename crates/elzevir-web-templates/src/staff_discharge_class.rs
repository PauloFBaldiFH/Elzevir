// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements of a class (docs/specs/circulation/discharge.md, items 24 to 24d).

use askama::Template;

use crate::{I18n, Notice};

/// The page that issues the statements of a class, with the classes before.
#[derive(Template)]
#[template(path = "staff_discharge_class_new.html")]
pub struct StaffDischargeClassNew<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The card numbers, as typed.
    pub cards: String,
    /// Whether the closing is chosen.
    pub closing: bool,
    /// Whether the operator checked that the patrons are leaving.
    pub leaving: bool,
    /// Why nothing was previewed or issued.
    pub refused: Vec<String>,
    /// What the class would do.
    pub preview: Option<DischargeClassPreview>,
    /// The classes before, the newest first.
    pub classes: Vec<DischargeClassLine>,
    /// How many classes there are over all the pages.
    pub total: usize,
    /// The previous page of the classes, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// What a class would do (item 24a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DischargeClassPreview {
    /// How many patrons can have the statement.
    pub can: usize,
    /// The counts, one line each.
    pub counts: Vec<String>,
    /// The first who can.
    pub sample: Vec<DischargeClassPatron>,
    /// "The first 50 of 120", when not all are shown.
    pub shown: Option<String>,
    /// Who cannot, each with the reason.
    pub cannot: Vec<DischargeClassPatron>,
    /// The numbers that are nobody's.
    pub not_found: Vec<String>,
}

/// A patron of a class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DischargeClassPatron {
    /// Their page of statements; none for a patron the account does not see.
    pub url: Option<String>,
    /// Their name.
    pub name: String,
    /// Their card number.
    pub cardnumber: String,
    /// Why they are left out; empty for the ones who are not.
    pub reason: String,
}

/// A class in the list and at the top of its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DischargeClassLine {
    /// Its number.
    pub id: i64,
    /// The kind of the statements.
    pub kind: String,
    /// When and who.
    pub about: String,
    /// How many of how many, and whether it was reversed.
    pub state: String,
}

/// The page of a class.
#[derive(Template)]
#[template(path = "staff_discharge_class.html")]
pub struct StaffDischargeClass<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The class.
    pub class: DischargeClassLine,
    /// What came of a form.
    pub notice: Option<Notice>,
    /// When it was reversed and by whom.
    pub reversed: Option<String>,
    /// How many statements stand, when the operator may reverse them.
    pub to_reverse: usize,
    /// Whether they are closings, whose reversal opens the records.
    pub closing: bool,
    /// The reason typed, when the reversal was refused.
    pub typed: Option<String>,
    /// The statements of the page.
    pub statements: Vec<DischargeClassStatement>,
    /// How many statements there are over all the pages.
    pub total: usize,
    /// Who was left out.
    pub left_out: Vec<DischargeClassPatron>,
    /// The previous page of the statements, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// A statement of a class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DischargeClassStatement {
    /// Whose.
    pub patron: DischargeClassPatron,
    /// The paper; none for one reversed, or where nothing prints.
    pub paper: Option<String>,
    /// Whether it was reversed.
    pub reversed: bool,
}
