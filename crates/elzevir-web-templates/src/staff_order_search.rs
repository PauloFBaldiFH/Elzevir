// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff search of order lines (docs/specs/acquisitions/orders.md, item 23; Koha:
//! `acqui/histsearch.pl`).

use askama::Template;

use crate::{BasketChoice, FundGroup, I18n, Notice, TransferBasket, TransferVendor};

/// One line the search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundLineRow {
    /// The line's number, sent when it is chosen for copying.
    pub id: i64,
    /// Where the line's page is.
    pub href: String,
    /// The record's title.
    pub title: String,
    /// The vendor's name.
    pub vendor: String,
    /// Where the vendor's baskets are.
    pub vendor_href: String,
    /// The basket's name.
    pub basket: String,
    /// Where the basket's page is.
    pub basket_href: String,
    /// The fund's code.
    pub fund: String,
    /// The status in words.
    pub status: String,
    /// Whether it is cancelled.
    pub cancelled: bool,
    /// The copies received of those ordered, in words.
    pub copies: String,
    /// The day ordered, as the language writes it.
    pub ordered_on: String,
}

/// The search form as typed, and what it found (item 23).
#[derive(Template)]
#[template(path = "staff_order_line_search.html")]
pub struct StaffOrderLineSearch<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the page says above the form.
    pub notices: Vec<Notice>,
    /// The title typed.
    pub title: String,
    /// The ISBN typed.
    pub isbn: String,
    /// The vendor typed.
    pub vendor: String,
    /// The basket typed.
    pub basket: String,
    /// What was typed for the library's own fields of baskets.
    pub own: String,
    /// Whether there is a box for them.
    pub own_fields: bool,
    /// The funds to choose, by budget, the chosen one selected.
    pub funds: Vec<FundGroup>,
    /// The statuses to choose, the chosen one selected.
    pub statuses: Vec<BasketChoice>,
    /// The first day typed, `YYYY-MM-DD`.
    pub from: String,
    /// The last day typed, `YYYY-MM-DD`.
    pub to: String,
    /// Whether the form asked for something, so the results are shown.
    pub searched: bool,
    /// How many lines were found, in words.
    pub count: String,
    /// The lines found, the newest first.
    pub rows: Vec<FoundLineRow>,
}

/// The page that copies chosen lines into an open basket (item 21; Koha:
/// `acqui/duplicate_orders.pl`).
#[derive(Template)]
#[template(path = "staff_order_line_copy.html")]
pub struct StaffOrderLineCopy<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the page says above the form.
    pub notices: Vec<Notice>,
    /// The form's token.
    pub csrf: String,
    /// The lines chosen, as the search lists them.
    pub rows: Vec<FoundLineRow>,
    /// The vendors with an open basket, the chosen one selected.
    pub vendors: Vec<TransferVendor>,
    /// The vendor chosen, once there is one.
    pub chosen: Option<i64>,
    /// The chosen vendor's open baskets, once a vendor is chosen.
    pub baskets: Option<Vec<TransferBasket>>,
    /// The funds to give every copy, by budget.
    pub funds: Vec<FundGroup>,
    /// The note typed for every copy.
    pub note: String,
    /// The note for the vendor typed for every copy.
    pub vendor_note: String,
}
