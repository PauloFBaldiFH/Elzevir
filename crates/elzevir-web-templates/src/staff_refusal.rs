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

/// The system did not finish what a staff member asked
/// (docs/specs/operations/system-health.md, item 16).
#[derive(Template)]
#[template(path = "staff_busy.html")]
pub struct StaffBusy<'a> {
    /// Interface texts.
    pub t: &'a I18n,
}

/// The same, to a visitor of the OPAC.
#[derive(Template)]
#[template(path = "opac_busy.html")]
pub struct OpacBusy<'a> {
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

/// The accounts of an OPAC that has none (docs/specs/opac/closed-catalog.md, item 10).
#[derive(Template)]
#[template(path = "opac_no_accounts.html")]
pub struct OpacNoAccounts<'a> {
    /// Interface texts, in the visitor's language.
    pub t: &'a I18n,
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
