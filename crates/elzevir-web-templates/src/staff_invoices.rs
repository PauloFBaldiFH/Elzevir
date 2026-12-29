// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of vendors' invoices (docs/specs/acquisitions/receiving.md, item 9):
//! the list with its filters, and one invoice with its header and the buttons that close,
//! reopen and delete it.

use askama::Template;

use crate::{
    BasketChoice, BasketFact, BasketTotalsView, FundGroup, I18n, Notice, OrderLineItems,
    PurchaseFilesLink,
};

/// The filters of the invoice list, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvoiceFilterView {
    /// The vendors to choose from, "any" first.
    pub vendors: Vec<BasketChoice>,
    /// The number typed.
    pub number: String,
    /// The words typed for the search index (receiving item 10).
    pub words: String,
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
    /// Its number in the Elzevir, which the merge form sends.
    pub id: i64,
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
    /// The records and copies received on it in words, or empty when none.
    pub received: String,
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
    /// Where the chosen invoices are merged, for staff with `merge_invoices` (item 5).
    pub merge: Option<String>,
}

/// One invoice chosen for a merge (item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRow {
    /// The invoice as the list shows it.
    pub invoice: InvoiceRow,
    /// Where the page keeps this one instead, or `None` for the one kept.
    pub keep: Option<String>,
}

/// The merge of invoices (item 5; Koha: `invoices.pl`, "Merge selected invoices").
#[derive(Template)]
#[template(path = "staff_invoice_merge.html")]
pub struct StaffInvoiceMerge<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// Notices of the last attempt.
    pub notices: Vec<Notice>,
    /// The invoices chosen, the kept one first.
    pub rows: Vec<MergeRow>,
    /// The header of the kept invoice, unless the invoices cannot be merged.
    pub form: Option<InvoiceForm>,
    /// The kept invoice's number in the Elzevir.
    pub kept: i64,
    /// The others, each as `id:row_version`.
    pub others: Vec<String>,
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

/// One adjustment of an invoice, as stored or as typed (item 6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdjustmentView {
    /// Where its form posts; none for staff who only see it.
    pub action: Option<String>,
    /// The version read, for an adjustment that exists.
    pub row_version: Option<i64>,
    /// The name of this sending of a new one's form, so that a form sent twice writes once;
    /// empty for none.
    pub send: String,
    /// Its amount, as typed or with every decimal place it holds.
    pub amount: String,
    /// Its amount as the language writes it, for staff who only see it.
    pub amount_text: String,
    /// The reasons to choose from, "none" first, its own selected.
    pub reasons: Vec<BasketChoice>,
    /// Its reason, or empty.
    pub reason: String,
    /// Its note.
    pub note: String,
    /// The funds it may be charged to, by budget.
    pub funds: Vec<FundGroup>,
    /// Whether no fund is chosen.
    pub no_fund: bool,
    /// Its fund, `CODE – Name`, or empty.
    pub fund: String,
    /// Whether it counts as ordered while the invoice is open.
    pub encumber: bool,
    /// The field a refusal names, or empty.
    pub refused_field: String,
}

impl AdjustmentView {
    /// Whether the last refusal names `field`.
    #[must_use]
    pub fn refused(&self, field: &str) -> bool {
        self.refused_field == field
    }
}

/// An invoice's adjustments (items 6 and 7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdjustmentsView {
    /// The adjustments, in the order they were added.
    pub rows: Vec<AdjustmentView>,
    /// The form of a new one, for staff with `invoices`.
    pub new: Option<AdjustmentView>,
    /// Their sum, as the language writes it.
    pub total: String,
    /// What of the shipping cost and the adjustments no fund counts, in words.
    pub outside: Option<String>,
}

/// "Receive a shipment": a vendor's invoices and a new one's form (receiving item 19;
/// Koha: `parcels.pl`).
#[derive(Template)]
#[template(path = "staff_shipments.html")]
pub struct StaffShipments<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// The page's heading, with the vendor's name.
    pub heading: String,
    /// Where the vendor's page is.
    pub vendor_href: String,
    /// Notices of the last attempt.
    pub notices: Vec<Notice>,
    /// The vendor's invoices: the open ones, or all of them.
    pub rows: Vec<InvoiceRow>,
    /// Whether the closed invoices are listed too.
    pub closed: bool,
    /// The same page with the closed invoices shown or hidden.
    pub toggle: String,
    /// The new invoice's form.
    pub form: InvoiceForm,
}

/// A line waiting to be received, as the receiving page lists it (receiving item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwaitingRow {
    /// Where the receipt form is.
    pub href: String,
    /// The record's title.
    pub title: String,
    /// The record's ISBN, or empty.
    pub isbn: String,
    /// The basket's name.
    pub basket: String,
    /// Where the basket is.
    pub basket_href: String,
    /// The fund's code.
    pub fund: String,
    /// The copies received of those ordered, in words.
    pub copies: String,
    /// The estimated cost of one copy with tax.
    pub estimated: String,
}

/// The copies and cost one fund received on an invoice (receiving item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundReceivedRow {
    /// The fund's code.
    pub fund: String,
    /// How many copies.
    pub quantity: i64,
    /// Their total with tax.
    pub total: String,
}

/// A line the invoice received, with the form that undoes its receipt (receiving item
/// 20; Koha: `parcel.pl`, "Cancel receipt").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedLineRow {
    /// The line as the invoice lists it.
    pub line: InvoiceLineRow,
    /// Where its receipt is undone.
    pub undo_href: String,
    /// The line's version, sent back with the undo.
    pub version: i64,
}

/// A way on for a book that no line waits for (receiving item 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingLink {
    /// The Fluent key of the link's text, which takes `name`.
    pub key: &'static str,
    /// The basket's name, or empty.
    pub name: String,
    /// Where it leads.
    pub href: String,
}

/// What a code read on the receiving page was for, when it did not open a line's form
/// (receiving items 24 and 27).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadingAnswer {
    /// Whether nothing can be received for it.
    pub refused: bool,
    /// The answer.
    pub text: String,
    /// What the library knows of the book.
    pub facts: Vec<BasketFact>,
    /// The ways on.
    pub links: Vec<ReadingLink>,
}

/// Receiving lines into an invoice (receiving items 19 and 20; Koha: `parcel.pl`).
#[derive(Template)]
#[template(path = "staff_receiving.html")]
pub struct StaffReceiving<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token, for undoing a receipt.
    pub csrf: &'a str,
    /// The page's heading, with the invoice's number.
    pub heading: String,
    /// Where the invoice's page is.
    pub invoice_href: String,
    /// Where the vendor's shipments are.
    pub shipments_href: String,
    /// Notices of the last receipt or undo, or why an undo was refused.
    pub notices: Vec<Notice>,
    /// Whether the invoice is closed, so it receives nothing more and keeps its receipts.
    pub closed: bool,
    /// What the last code read was for (item 24).
    pub reading: Option<ReadingAnswer>,
    /// The Items received on the invoice, for staff who may put them in a label batch
    /// (item 25).
    pub label_items: Vec<i64>,
    /// The title filter typed.
    pub title: String,
    /// The ISBN filter typed.
    pub isbn: String,
    /// The basket filter typed.
    pub basket: String,
    /// The vendor's lines waiting, filtered; empty on a closed invoice.
    pub awaiting: Vec<AwaitingRow>,
    /// The lines received on the invoice.
    pub received: Vec<ReceivedLineRow>,
    /// What each fund received on it.
    pub funds: Vec<FundReceivedRow>,
    /// The total with tax of the lines received.
    pub total: String,
}

/// The form that receives one line into an invoice (receiving items 12 to 15; Koha:
/// `orderreceive.pl`).
#[derive(Template)]
#[template(path = "staff_receipt.html")]
pub struct StaffReceipt<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// The page's heading, with the record's title.
    pub heading: String,
    /// Where the invoice's receiving page is.
    pub back: String,
    /// Notices of the last attempt.
    pub notices: Vec<Notice>,
    /// What the line is: its basket, fund, copies and prices on ordering.
    pub facts: Vec<BasketFact>,
    /// Where the form posts.
    pub action: String,
    /// The line's version read.
    pub line_version: i64,
    /// The invoice's version read.
    pub invoice_version: i64,
    /// The copies typed.
    pub copies: String,
    /// The most copies one receipt takes.
    pub most: u16,
    /// The day received typed, `YYYY-MM-DD`.
    pub received_on: String,
    /// Whether staff said a day before the order is right.
    pub early: bool,
    /// The funds to choose from, by budget.
    pub funds: Vec<FundGroup>,
    /// The unit price typed.
    pub price: String,
    /// The currencies of the price: the active one first, then those offered.
    pub currencies: Vec<BasketChoice>,
    /// The tax rate on receiving typed, as a percentage.
    pub tax_rate: String,
    /// The replacement price typed.
    pub replacement: String,
    /// The internal note typed.
    pub note: String,
    /// The line's Items still on order, ticked when they came (receiving item 16).
    pub items: Vec<BasketChoice>,
    /// The fields of the Items made on receiving, when the basket makes them then
    /// (receiving item 17).
    pub made: Option<OrderLineItems>,
    /// The branches the copies are of (receiving item 17a).
    pub shares: Option<crate::OrderLineShares>,
    /// The suggestion the line was ordered for (receiving item 18).
    pub suggestion: Option<ReceiptSuggestion>,
    /// The field a refusal names, or empty.
    pub refused_field: String,
}

/// The suggestion a receipt makes available, on the receipt form (receiving item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptSuggestion {
    /// What the reader asked for.
    pub title: String,
    /// The suggestion's page.
    pub link: String,
    /// The reader, with the card number, while the record has one.
    pub reader: Option<String>,
    /// Whether it is available already, so the receipt sends no notice.
    pub available: bool,
    /// The library's staff reasons, the one chosen selected.
    pub reasons: Vec<BasketChoice>,
    /// Whether "other" is chosen.
    pub other: bool,
    /// The reason typed under "other".
    pub typed: String,
}

impl StaffReceipt<'_> {
    /// Whether the last refusal names `field`.
    #[must_use]
    pub fn refused(&self, field: &str) -> bool {
        self.refused_field == field
    }
}

/// One line received on an invoice (item 9; Koha: `invoice.pl`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceLineRow {
    /// Where the line's page is.
    pub href: String,
    /// The record's title.
    pub title: String,
    /// Where the line's basket is.
    pub basket_href: String,
    /// The basket's name.
    pub basket: String,
    /// The fund's code.
    pub fund: String,
    /// The copies.
    pub quantity: i64,
    /// The day received, as the language writes it.
    pub received_on: String,
    /// The estimated cost of one copy with tax.
    pub estimated: String,
    /// The unit price on receiving with tax.
    pub actual: String,
    /// The line's total with tax.
    pub total: String,
    /// The price as the invoice shows it in another currency, or empty.
    pub invoice_price: String,
}

/// An invoice's received lines and its totals (item 9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvoiceLinesView {
    /// The lines, by basket, then title.
    pub rows: Vec<InvoiceLineRow>,
    /// Their totals by tax rate and in all; `None` without lines.
    pub totals: Option<BasketTotalsView>,
    /// The lines' total without tax, plus the adjustments and the shipping cost.
    pub grand_excluded: String,
    /// The lines' total with tax, plus the adjustments and the shipping cost.
    pub grand_included: String,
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
    /// Its adjustments, for an invoice that exists.
    pub adjustments: Option<AdjustmentsView>,
    /// Its received lines, for an invoice that exists.
    pub lines: Option<InvoiceLinesView>,
    /// Where it receives lines, for an open invoice and staff with `receive`.
    pub receive: Option<String>,
    /// Its documents, once it exists (docs/specs/acquisitions/purchase-documents.md).
    pub documents: Option<PurchaseFilesLink>,
    /// The link that fills the library's own fields, for who may.
    pub fields: Option<PurchaseFilesLink>,
    /// The invoice's History, once it exists (docs/specs/catalog/history.md, section 8).
    pub history: Option<String>,
}

/// The library's list of reasons for adjustments (item 7).
#[derive(Template)]
#[template(path = "staff_adjustment_reasons.html")]
pub struct StaffAdjustmentReasons<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// Each reason, by id and name, by name.
    pub reasons: Vec<(i64, String)>,
    /// Whether the staff member may change the list (`invoices`).
    pub changes: bool,
}
