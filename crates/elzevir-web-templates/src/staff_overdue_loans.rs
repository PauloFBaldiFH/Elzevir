// SPDX-License-Identifier: GPL-3.0-or-later
//! The loans overdue at the active branch, as a work list
//! (docs/specs/circulation/overdue-list.md).

use askama::Template;

use crate::I18n;

/// The page of the overdue loans.
#[derive(Template)]
#[template(path = "staff_overdue_loans.html")]
pub struct StaffOverdueLoans<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The active branch the list is of; `None` for an institution without branches.
    pub branch: Option<String>,
    /// "Loans 1 to 50 of 120", or that none is overdue.
    pub status: String,
    /// The orders the list can take, the current one marked.
    pub orders: Vec<OverdueSort>,
    /// The loans of this page.
    pub rows: Vec<OverdueRow>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// An order of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdueSort {
    /// Its name.
    pub text: String,
    /// The first page of the list in this order.
    pub href: String,
    /// Whether the list is in it.
    pub current: bool,
}

/// An overdue loan: the Item, and never who has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdueRow {
    /// The Item's barcode, or that it has none.
    pub barcode: String,
    /// The Item's page, for who may open it.
    pub item_url: Option<String>,
    /// The title.
    pub title: String,
    /// When the loan was due.
    pub due: String,
    /// How late it is, in words.
    pub late: String,
}
