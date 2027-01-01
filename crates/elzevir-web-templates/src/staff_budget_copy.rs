// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page that copies a budget to close the year
//! (docs/specs/acquisitions/budgets.md, item 24).

use askama::Template;

use crate::{I18n, Notice};

/// The copy form's fields, as typed or as first offered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BudgetCopyForm {
    /// The copy's description.
    pub description: String,
    /// The copy's first day, `YYYY-MM-DD`.
    pub first_day: String,
    /// The copy's last day, `YYYY-MM-DD`.
    pub last_day: String,
    /// The percentage the amounts change by, as typed.
    pub percent: String,
    /// The step the changed amounts are cut down to, as typed.
    pub step: String,
    /// Whether every fund starts at zero.
    pub zero_funds: bool,
    /// Whether the original becomes inactive.
    pub retire_original: bool,
    /// The form's sending, so that the same one sent twice makes one copy.
    pub send: String,
}

/// The copy page (item 24).
#[derive(Template)]
#[template(path = "staff_budget_copy.html")]
pub struct StaffBudgetCopy<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Why the last attempt was refused.
    pub notices: Vec<Notice>,
    /// The budget copied.
    pub id: i64,
    /// Its description, for the heading.
    pub original: String,
    /// How many funds come with the copy, as shown.
    pub funds_label: String,
    /// The form.
    pub form: BudgetCopyForm,
    /// How to type the step, with an example in the page's language.
    pub step_hint: String,
}
