// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages a signed-in staff member gets in place of an empty answer: refused by
//! permission, and nothing at the address (interface §22 item 16).

use askama::Template;

use crate::I18n;

/// The refusal by permission (docs/specs/operations/staff-profiles.md, items 27 to 29).
#[derive(Template)]
#[template(path = "staff_refusal.html")]
pub struct StaffRefusal<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The fact: which account may not open which screen.
    pub fact: String,
    /// The value, the source and the next step, one sentence each, in that order.
    pub lines: Vec<String>,
}

/// What was sent was refused before the page of its form could answer.
#[derive(Template)]
#[template(path = "staff_not_done.html")]
pub struct StaffNotDone<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was refused and why, one sentence.
    pub fact: String,
    /// The page it was sent from.
    pub back: &'a str,
}

/// A staff member's own password (docs/specs/operations/staff-profiles.md, item 15b).
#[derive(Template)]
#[template(path = "staff_own_password.html")]
pub struct StaffOwnPassword<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token.
    pub csrf: &'a str,
    /// Whose password it is.
    pub login: &'a str,
    /// Whether it was just changed.
    pub changed: bool,
    /// Why it was not changed.
    pub refused: Option<String>,
    /// Whether the account enters by the institution's login alone, where its password is.
    pub elsewhere: bool,
}

/// The system did not finish what a staff member asked
/// (docs/specs/operations/system-health.md, item 16).
#[derive(Template)]
#[template(path = "staff_busy.html")]
pub struct StaffBusy<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What happened: it is busy, the disk is full, or something went wrong inside it.
    pub fact: String,
    /// Whether nothing can be recorded until someone frees space, so that trying again does
    /// nothing.
    pub disk_full: bool,
    /// The code that finds the failure in the log.
    pub code: String,
}

/// The same, to a visitor of the OPAC.
#[derive(Template)]
#[template(path = "opac_busy.html")]
pub struct OpacBusy<'a> {
    /// Interface texts, in the visitor's language.
    pub t: &'a I18n,
    /// What happened: it is busy, or something went wrong inside it.
    pub fact: String,
    /// The code that finds the failure in the log.
    pub code: String,
}

/// Nothing answers a visitor of the OPAC at the address asked
/// (docs/specs/opac/search-and-record.md, item 8).
#[derive(Template)]
#[template(path = "opac_no_address.html")]
pub struct OpacNoAddress<'a> {
    /// Interface texts, in the visitor's language.
    pub t: &'a I18n,
}

/// The OPAC while the library keeps it closed (docs/specs/opac/maintenance.md).
#[derive(Template)]
#[template(path = "opac_maintenance.html")]
pub struct OpacMaintenance<'a> {
    /// Interface texts, in the visitor's language.
    pub t: &'a I18n,
}

/// What the library does not offer on its OPAC, asked by its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotOffered {
    /// The accounts of patrons (docs/specs/opac/closed-catalog.md, item 10).
    Accounts,
    /// Placing holds (docs/specs/opac/patron-account.md, item 23d).
    Holds,
}

/// The page that says so.
#[derive(Template)]
#[template(path = "opac_not_offered.html")]
pub struct OpacNotOffered<'a> {
    /// Interface texts, in the visitor's language.
    pub t: &'a I18n,
    /// What was asked.
    pub what: NotOffered,
}

/// Nothing answers at the address asked.
#[derive(Template)]
#[template(path = "staff_not_found.html")]
pub struct StaffNotFound<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The address asked, as the reader wrote it.
    pub address: &'a str,
}

/// A change of the active branch that was refused because the branch does not exist
/// (docs/specs/operations/staff-profiles.md, item 53).
#[derive(Template)]
#[template(path = "staff_branch_refused.html")]
pub struct StaffBranchRefused<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was refused.
    pub title: String,
    /// The fact: which branch was asked for.
    pub fact: String,
    /// Where the session stays, and the next step.
    pub lines: Vec<String>,
    /// The screen the operator came from.
    pub back: &'a str,
}
