// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of baskets of orders (docs/specs/acquisitions/orders.md, items 1, 4 and
//! 24): the vendors to order from, a vendor's baskets, and one basket with its header and
//! users.

use askama::Template;

use crate::{BasketTotalsView, I18n, Notice, OrderLineRow, OrderSheetChoice, PurchaseFilesLink};

/// One choice of a select or a box of a list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketChoice {
    /// The value sent.
    pub value: String,
    /// The label shown.
    pub label: String,
    /// Whether it is chosen.
    pub selected: bool,
}

/// One vendor on the page that starts ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderVendorRow {
    /// Where its baskets are.
    pub href: String,
    /// Its name.
    pub name: String,
    /// Whether it is active.
    pub active: bool,
    /// Its open and closed baskets, in words.
    pub baskets: String,
}

/// The vendors to order from, each with its baskets (item 24).
#[derive(Template)]
#[template(path = "staff_order_vendors.html")]
pub struct StaffOrderVendors<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The vendors, active ones first, by name.
    pub rows: Vec<OrderVendorRow>,
}

/// One basket in a vendor's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketRow {
    /// Where the basket's page is.
    pub href: String,
    /// Its name.
    pub name: String,
    /// The day it was created, as the language writes it.
    pub created: String,
    /// Its state in words: open, standing or closed on a day.
    pub state: String,
    /// Whether it is closed.
    pub closed: bool,
}

/// A vendor's baskets (item 24).
#[derive(Template)]
#[template(path = "staff_vendor_baskets.html")]
pub struct StaffVendorBaskets<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The page's heading, naming the vendor.
    pub heading: String,
    /// Where the vendor's page is, for staff with the vendors permission.
    pub vendor_page: Option<String>,
    /// Where a new basket starts; none for an inactive vendor (item 1).
    pub new_basket: Option<String>,
    /// Where the vendor's basket groups are, for staff who keep them (item 9).
    pub groups_page: Option<String>,
    /// What the last change did, such as deleting a basket (item 7).
    pub notices: Vec<Notice>,
    /// The baskets, newest first.
    pub rows: Vec<BasketRow>,
}

/// The basket header form, as typed (item 1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketForm {
    /// Where it posts.
    pub action: String,
    /// The version read, for a basket that exists.
    pub row_version: Option<i64>,
    /// The name of this sending of a new one's form, so that a form sent twice writes once;
    /// empty for none.
    pub send: String,
    /// The name as typed.
    pub name: String,
    /// The note for staff as typed.
    pub note: String,
    /// The note for the vendor as typed.
    pub vendor_note: String,
    /// The branch that pays.
    pub billing_branches: Vec<BasketChoice>,
    /// The branch the Items go to.
    pub delivery_branches: Vec<BasketChoice>,
    /// The branch that manages it.
    pub managing_branches: Vec<BasketChoice>,
    /// Whether it is standing.
    pub standing: bool,
    /// When its Items are made, the library's default first.
    pub items_made: Vec<BasketChoice>,
    /// The vendor's contracts in force, and the one the basket names.
    pub contracts: Vec<BasketChoice>,
    /// The field a refusal names; empty for none.
    pub refused_field: String,
}

impl BasketForm {
    /// Whether a refusal names `field`.
    #[must_use]
    pub fn refused(&self, field: &str) -> bool {
        self.refused_field == field
    }
}

/// The form that replaces a basket's users (item 4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketUsersForm {
    /// Where it posts.
    pub action: String,
    /// The version read.
    pub row_version: i64,
    /// The active staff accounts, by login, the users ticked.
    pub staff: Vec<BasketChoice>,
}

/// The button that closes an open basket or reopens a closed one (items 5 and 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketClosing {
    /// Where it posts.
    pub action: String,
    /// The version read.
    pub row_version: i64,
    /// Whether it closes the basket; reopens it otherwise.
    pub close: bool,
    /// Whether closing offers to put the basket in a new group (item 9).
    pub offer_group: bool,
    /// Whether the basket is in a group, so it is not reopened (item 6).
    pub grouped: bool,
}

/// The form that deletes a basket, for staff with `delete_baskets` who manage it
/// (item 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketDeleting {
    /// Where it posts.
    pub action: String,
    /// The version read.
    pub row_version: i64,
    /// Why it is not deleted now: some of its lines were received.
    pub kept: Option<String>,
}

/// One fact of a basket shown to staff who may not change it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketFact {
    /// What it is.
    pub label: String,
    /// Its value.
    pub value: String,
}

/// A basket: a new one's form, or a stored one's facts and, for staff who may manage it,
/// its forms (items 1 and 4).
#[derive(Template)]
#[template(path = "staff_basket.html")]
pub struct StaffBasket<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The page's heading: the basket's name, or "New basket".
    pub heading: String,
    /// The vendor's name.
    pub vendor: String,
    /// Where the vendor's baskets are.
    pub baskets_page: String,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The stored basket's facts.
    pub facts: Vec<BasketFact>,
    /// Who manages the basket, for staff who may not (item 4).
    pub managed_by: Option<String>,
    /// The header form, for staff who may manage the basket.
    pub form: Option<BasketForm>,
    /// The users form, for staff who may manage a stored basket.
    pub users: Option<BasketUsersForm>,
    /// Closing or reopening, for staff who may manage a stored basket that is not
    /// standing (items 5 and 6).
    pub closing: Option<BasketClosing>,
    /// The form that deletes the basket (item 7).
    pub deleting: Option<BasketDeleting>,
    /// Where "Send order" posts, for staff who may manage a basket with lines when the
    /// library has a mail server (item 8).
    pub send_order: Option<String>,
    /// Its orders by EDIFACT, when a connection takes them (docs/specs/acquisitions/edifact.md,
    /// item 39).
    pub edi: Option<crate::EdiOrdersPart>,
    /// The basket's History, once it exists (docs/specs/catalog/history.md, section 8).
    pub history: Option<String>,
    /// Its documents, once it exists (docs/specs/acquisitions/purchase-documents.md).
    pub documents: Option<PurchaseFilesLink>,
    /// The link that fills the library's own fields, for who may.
    pub fields: Option<PurchaseFilesLink>,
    /// A stored basket's lines; `None` for a new basket, or when the library keeps no
    /// lines (item 24).
    pub lines: Option<Vec<OrderLineRow>>,
    /// The form that writes the lines to a spreadsheet (order-sheets.md, item 9).
    pub sheet: Option<OrderSheetChoice>,
    /// Where a line is added, for staff who may manage an open basket (item 13).
    pub new_line: Option<String>,
    /// The totals of the lines, when there are lines (item 24).
    pub totals: Option<BasketTotalsView>,
}

/// The library's reasons for cancelling an order line
/// (docs/specs/acquisitions/orders.md, item 19).
#[derive(Template)]
#[template(path = "staff_cancel_reasons.html")]
pub struct StaffCancelReasons<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// Each reason, by id and name, by name.
    pub reasons: Vec<(i64, String)>,
}
