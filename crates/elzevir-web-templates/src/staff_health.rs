// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the system's health (docs/specs/operations/system-health.md, items 1 to 13).

use askama::Template;

use crate::I18n;

/// Every part of the system.
#[derive(Template)]
#[template(path = "staff_health.html")]
pub struct StaffHealth<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many parts need attention.
    pub troubled: u64,
    /// The parts.
    pub parts: Vec<HealthPart>,
    /// The date of the computer, when it waits for somebody to confirm it.
    pub clock: Option<HealthClock<'a>>,
}

/// The date in doubt, and what to look at before confirming it
/// (docs/specs/operations/clock.md, items 6 and 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthClock<'a> {
    /// Anti-forgery token of the form.
    pub csrf: &'a str,
    /// What is wrong, or was.
    pub why: String,
    /// What the computer says it is now.
    pub now: String,
    /// Whether the last answer could not be recorded.
    pub failed: bool,
    /// How many open loans were made or renewed by the date in doubt, in words; `None` when
    /// there is none.
    pub loans: Option<String>,
    /// The first of them.
    pub rows: Vec<ClockLoan>,
}

/// An open loan dated by the clock in doubt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockLoan {
    /// The Item's barcode, or that it has none.
    pub barcode: String,
    /// Where the Item's loan is, for who may open it.
    pub url: Option<String>,
    /// The title.
    pub title: String,
    /// When the loan is due.
    pub due: String,
}

/// One part of the system, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthPart {
    /// Its name.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// How it is now.
    pub now: Vec<String>,
    /// What is wrong, and what to do about each.
    pub troubles: Vec<String>,
    /// Where to see more: the address and its text.
    pub link: Option<(String, String)>,
}
