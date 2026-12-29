// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of budgets (docs/specs/acquisitions/budgets.md, items 8, 13 and 14).

use askama::Template;

use crate::{I18n, Notice};

/// One budget in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetRow {
    /// The budget's number.
    pub id: i64,
    /// The description.
    pub description: String,
    /// The first and last days, as shown.
    pub days: String,
    /// The total to the cent, as shown; `None` when the budget has none.
    pub total: Option<String>,
    /// How many funds the budget has.
    pub funds: usize,
    /// The number of funds, as shown.
    pub funds_label: String,
    /// Whether funds of the budget may be spent from.
    pub active: bool,
    /// Whether the budget's funds are frozen.
    pub locked: bool,
}

/// The form that adds a budget or edits one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetForm {
    /// The mark of the record as the form read it (budgets.md, item 28).
    pub read: String,
    /// The budget being edited; `None` when adding.
    pub editing: Option<i64>,
    /// The description as typed.
    pub description: String,
    /// The first day, `YYYY-MM-DD`.
    pub first_day: String,
    /// The last day, `YYYY-MM-DD`.
    pub last_day: String,
    /// The total as typed.
    pub total: String,
    /// Whether the active box is ticked.
    pub active: bool,
    /// Whether the locked box is ticked.
    pub locked: bool,
}

/// The budgets page (item 14).
#[derive(Template)]
#[template(path = "staff_budgets.html")]
pub struct StaffBudgets<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The budgets: active ones first, then the latest first.
    pub rows: Vec<BudgetRow>,
    /// The add or edit form; `None` when the reader may only see budgets, and then the
    /// rows offer no change either.
    pub form: Option<BudgetForm>,
    /// How to type the total, with an example in the page's language.
    pub total_hint: String,
}
