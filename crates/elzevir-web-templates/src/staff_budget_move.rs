// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page that moves a budget's awaited order lines to another budget at the year
//! close (docs/specs/acquisitions/budgets.md, items 25 and 26; orders.md, item 22).

use askama::Template;

use crate::{I18n, Notice};

/// A budget that may take the lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveTarget {
    /// The budget.
    pub id: i64,
    /// Its description.
    pub description: String,
    /// Whether the form has it chosen.
    pub chosen: bool,
}

/// What the move did with one fund of the budget closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedFundRow {
    /// The fund's code.
    pub code: String,
    /// Whether the other budget has a fund with this code; otherwise the lines stayed.
    pub matched: bool,
    /// How many lines moved, as shown.
    pub lines: String,
    /// What was added to the match's amount, as shown.
    pub added: String,
    /// Why nothing was added: an earlier close had carried it, with its day.
    pub carried: Option<String>,
}

/// The move page.
#[derive(Template)]
#[template(path = "staff_budget_move.html")]
pub struct StaffBudgetMove<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The outcome of the last attempt.
    pub notices: Vec<Notice>,
    /// The budget closed.
    pub id: i64,
    /// Its description, for the heading.
    pub original: String,
    /// The active, unlocked budgets that may take the lines.
    pub targets: Vec<MoveTarget>,
    /// Whether the unspent amounts are to be added.
    pub move_unspent: bool,
    /// What the move did, once it ran.
    pub report: Option<Vec<MovedFundRow>>,
}
