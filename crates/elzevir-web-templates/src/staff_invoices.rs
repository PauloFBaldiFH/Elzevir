// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of vendors' invoices (docs/specs/acquisitions/receiving.md, item 9):
//! the list with its filters, and one invoice with its header and the buttons that close,
//! reopen and delete it.

use askama::Template;

use crate::{BasketChoice, BasketFact, FundGroup, I18n, Notice};

/// The filters of the invoice list, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvoiceFilterView {
    /// The vendors to choose from, "any" first.
    pub vendors: Vec<BasketChoice>,
    /// The number typed.
    pub number: String,
    /// The first shipment day typed, `YYYY-MM-DD`.
    pub shipped_from: String,
    /// The last shipment day typed.
    pub shipped_to: String,
    /// The first billing day typed.
    pub billed_from: String,
    /// The last billing day typed.
    pub billed_to: String,
    /// Any, open or closed.
    pub states: Vec<BasketChoice>,
}

/// One invoice in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceRow {
    /// Where its page is.
    pub href: String,
    /// Its number.
    pub number: String,
    /// Its vendor's name.
    pub vendor: String,
    /// Its shipment day, as the language writes it, or empty.
    pub shipped: String,
    /// Its billing day, as the language writes it, or empty.
    pub billed: String,
    /// Its shipping cost, or empty.
    pub shipping: String,
    /// Its closing day in words, or empty while it is open.
    pub closed: String,
}

/// The invoice list (item 9; Koha: `invoices.pl`).
#[derive(Template)]
#[template(path = "staff_invoices.html")]
pub struct StaffInvoices<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Notices of the last change.
    pub notices: Vec<Notice>,
    /// The filters.
    pub filter: InvoiceFilterView,
    /// The invoices of the page.
    pub rows: Vec<InvoiceRow>,
    /// How many the filter finds, in words.
    pub count: String,
    /// Where the page before is, if any.
    pub previous: Option<String>,
    /// Where the page after is, if any.
    pub next: Option<String>,
    /// Where a new invoice starts, for staff with `invoices`.
    pub new_invoice: Option<String>,
}

/// An invoice that already has the number typed (item 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceDuplicate {
    /// Where its page is.
    pub href: String,
    /// Its number and days, in words.
    pub label: String,
}

/// The header form of an invoice, as typed (item 1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvoiceForm {
    /// Where it posts.
    pub action: String,
    /// The version read, for an invoice that exists.
    pub row_version: Option<i64>,
    /// The vendors to choose from, for a new invoice only: the vendor does not change.
    pub vendors: Option<Vec<BasketChoice>>,
    /// The number typed.
    pub number: String,
    /// The shipment day typed, `YYYY-MM-DD`.
    pub shipped_on: String,
    /// The billing day typed.
    pub billed_on: String,
    /// The shipping cost typed.
    pub shipping: String,
    /// The funds the shipping cost may be charged to, by budget.
    pub funds: Vec<FundGroup>,
    /// Whether no fund is chosen.
    pub no_fund: bool,
    /// The field a refusal names, or empty.
    pub refused_field: String,
    /// The vendor's invoices with the same number, which saving again confirms.
    pub duplicates: Vec<InvoiceDuplicate>,
}

impl InvoiceForm {
    /// Whether the last refusal names `field`.
    #[must_use]
    pub fn refused(&self, field: &str) -> bool {
        self.refused_field == field
    }
}

/// A button that closes, reopens or deletes an invoice (items 4 and 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceButton {
    /// Where it posts.
    pub action: String,
    /// The version read.
    pub row_version: i64,
}

/// One invoice: a new one's form, or a stored one's facts and, for staff who may, its
/// forms (items 1, 2, 4 and 5; Koha: `invoice.pl`).
#[derive(Template)]
#[template(path = "staff_invoice.html")]
pub struct StaffInvoice<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// The page's heading.
    pub heading: String,
    /// Notices of the last change.
    pub notices: Vec<Notice>,
    /// What the invoice is, for one that exists.
    pub facts: Vec<BasketFact>,
    /// The header form, for staff with `invoices`.
    pub form: Option<InvoiceForm>,
    /// Closes the open invoice, for staff with `invoices`.
    pub close: Option<InvoiceButton>,
    /// Reopens the closed invoice, for staff with `reopen_invoices` and `invoices`.
    pub reopen: Option<InvoiceButton>,
    /// Deletes the invoice, for staff with `delete_invoices`.
    pub delete: Option<InvoiceButton>,
}
