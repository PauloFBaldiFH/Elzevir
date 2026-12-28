// SPDX-License-Identifier: GPL-3.0-or-later
//! A fund's money on the line form and the pending lists of purchasing
//! (docs/specs/acquisitions/fund-in-view.md).

use askama::Template;

use crate::{BasketFact, I18n, Notice};

/// A fund's money before and after the line on the screen (items 1 to 4), alone, as the
/// form's script asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Template)]
#[template(path = "staff_order_line_fund.html")]
pub struct OrderLineFund {
    /// The fund's figures, in the order the page says them.
    pub facts: Vec<BasketFact>,
    /// The sentence that says what is left after the line, or why it cannot be said.
    pub summary: String,
    /// Whether the line costs more than there is.
    pub overdrawn: bool,
    /// The warnings that saving would show.
    pub warnings: Vec<String>,
}

/// One of the pending lists, as a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingTab {
    /// The list's address.
    pub href: String,
    /// Its name.
    pub title: String,
    /// Whether it is the one shown.
    pub current: bool,
}

/// A column of a pending list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingColumn {
    /// Its heading.
    pub label: String,
    /// Whether it holds numbers.
    pub number: bool,
}

/// A cell of a pending list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCell {
    /// What it says.
    pub text: String,
    /// What it opens.
    pub href: Option<String>,
}

/// What waits in purchasing, one list at a time (items 8 and 9).
#[derive(Template)]
#[template(path = "staff_purchase_pendings.html")]
pub struct StaffPurchasePendings<'a> {
    /// The operator's language.
    pub t: &'a I18n,
    /// What was refused.
    pub notices: Vec<Notice>,
    /// The lists the person may read.
    pub tabs: Vec<PendingTab>,
    /// The list's name.
    pub title: String,
    /// What it holds and why.
    pub hint: String,
    /// The days of the open baskets' form, for that list.
    pub days: Option<String>,
    /// The list's name in the address.
    pub list: &'static str,
    /// How many entries the list has.
    pub count: String,
    /// In which order they are.
    pub order: String,
    /// Its columns.
    pub columns: Vec<PendingColumn>,
    /// Its rows, a cell for each column.
    pub rows: Vec<Vec<PendingCell>>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}
