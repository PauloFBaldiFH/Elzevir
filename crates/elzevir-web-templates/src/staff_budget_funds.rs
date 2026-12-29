// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of one budget and its fund tree (docs/specs/acquisitions/budgets.md, items 9
//! to 14).

use askama::Template;

use crate::{I18n, Notice};

/// The budget the page is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetHead {
    /// The budget's number.
    pub id: i64,
    /// The description.
    pub description: String,
    /// The first and last days, as shown.
    pub days: String,
    /// The total to the cent; `None` when the budget has none.
    pub total: Option<String>,
    /// What its top funds were given, to the cent.
    pub given: String,
    /// What is still free of the total; `None` without a total.
    pub free: Option<String>,
    /// Whether its funds are offered for new orders.
    pub active: bool,
    /// Whether its funds are frozen.
    pub locked: bool,
}

/// One fund of the tree, in the order the tree is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundRow {
    /// The fund's number.
    pub id: i64,
    /// The code.
    pub code: String,
    /// The name.
    pub name: String,
    /// How deep it sits: 0 for a top fund, at most 5 for the drawing.
    pub depth: usize,
    /// The branch's name, when the fund has one.
    pub branch: Option<String>,
    /// What it was given, to the cent.
    pub allocated: String,
    /// What is still free for its own funds; `None` when it has none.
    pub free: Option<String>,
    /// Whether it has funds under it, which keeps it from being deleted.
    pub parent: bool,
    /// Who may use it, in short.
    pub rule: String,
    /// Its owner, as shown; `None` without one.
    pub owner: Option<String>,
    /// How many staff members it names as users, as shown; `None` without any.
    pub users: Option<String>,
}

/// A choice of a select of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundChoice {
    /// The value sent.
    pub value: String,
    /// The label shown.
    pub label: String,
    /// Whether it is chosen.
    pub selected: bool,
}

/// The form that adds a fund or edits one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundForm {
    /// The mark of the record as the form read it (budgets.md, item 28).
    pub read: String,
    /// The fund being edited and its code; `None` when adding.
    pub editing: Option<(i64, String)>,
    /// The code as typed.
    pub code: String,
    /// The name as typed.
    pub name: String,
    /// The funds it may go under, the first choice being none.
    pub parents: Vec<FundChoice>,
    /// The branches, the first choice being none.
    pub branches: Vec<FundChoice>,
    /// The amount given, as typed.
    pub allocated: String,
    /// The warning percentage, as typed.
    pub warn_percent: String,
    /// The warning amount, as typed.
    pub warn_amount: String,
    /// The notes as typed.
    pub notes: String,
    /// The staff members who may own it, the first choice being none.
    pub owners: Vec<FundChoice>,
    /// The four rules of who may use it.
    pub access: Vec<FundChoice>,
    /// The staff members who may be named as its users, ticked when named.
    pub users: Vec<FundChoice>,
    /// The branch the staff member works at, sent along with the form.
    pub desk: String,
}

/// A line behind a fund's total (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundUseLine {
    /// The line's page.
    pub href: String,
    /// The record's title.
    pub title: String,
    /// What it adds to the total.
    pub amount: String,
}

/// Ordered, spent and available, for a fund or its subtree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FundUseSums {
    /// Ordered and not received.
    pub ordered: String,
    /// Received.
    pub spent: String,
    /// Allocated less ordered and spent.
    pub available: String,
    /// Whether available is below zero.
    pub overdrawn: bool,
}

/// How a fund is used (items 16 to 20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundUseRow {
    /// The code.
    pub code: String,
    /// The name.
    pub name: String,
    /// How deep it sits, as in the tree.
    pub depth: usize,
    /// What it was given.
    pub allocated: String,
    /// Its own lines.
    pub own: FundUseSums,
    /// With every fund under it; `None` for a fund with none.
    pub subtree: Option<FundUseSums>,
    /// The warnings its thresholds give.
    pub warnings: Vec<String>,
    /// The lines behind its ordered amount.
    pub ordered_lines: Vec<FundUseLine>,
    /// The lines behind its spent amount.
    pub spent_lines: Vec<FundUseLine>,
}

/// The page of one budget (item 14).
#[derive(Template)]
#[template(path = "staff_budget_funds.html")]
pub struct StaffBudgetFunds<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The budget.
    pub budget: BudgetHead,
    /// Its funds, each under its parent.
    pub rows: Vec<FundRow>,
    /// The add or edit form; `None` when the reader may not change funds or the budget
    /// is locked.
    pub form: Option<FundForm>,
    /// How to type amounts, with an example in the page's language.
    pub amount_hint: String,
    /// The branches the staff member may say they work at, the first being none; empty
    /// when it does not matter to them (item 12).
    pub desks: Vec<FundChoice>,
    /// The branch chosen, sent along with each change.
    pub desk: String,
    /// How each fund is used; `None` when the library keeps no order lines.
    pub uses: Option<Vec<FundUseRow>>,
    /// Whether the amounts include tax, as `[acquisitions]` says (item 19).
    pub with_tax: bool,
}
