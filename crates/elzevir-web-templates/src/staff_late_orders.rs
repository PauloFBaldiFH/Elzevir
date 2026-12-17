// SPDX-License-Identifier: GPL-3.0-or-later
//! The late orders page (docs/specs/acquisitions/late-orders.md, items 5 to 7): the
//! filter form, the late lines with Koha's columns and their totals, the expected date's
//! field on each line, and the tick boxes of the CSV export.

use askama::Template;

use crate::{I18n, Notice};

/// A vendor the vendor choice offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LateVendorChoice {
    /// The vendor's number.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it is the vendor chosen.
    pub chosen: bool,
}

/// One late line as the page lists it (Koha: `acqui/lateorders.tt`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LateOrderRow {
    /// The line's number.
    pub line: i64,
    /// Whether its tick box starts ticked.
    pub ticked: bool,
    /// The version the expected date's form names.
    pub row_version: i64,
    /// The basket's closing day with the days since.
    pub closed: String,
    /// The expected date as shown; empty when there is none.
    pub expected: String,
    /// The expected date as the date field reads it (`YYYY-MM-DD`).
    pub expected_value: String,
    /// The vendor's name.
    pub vendor: String,
    /// The record's title.
    pub title: String,
    /// Its main contributor; empty when none.
    pub author: String,
    /// Its publisher and date; empty when none.
    pub published: String,
    /// Copies ordered.
    pub quantity: u32,
    /// The retail price times the copies still to receive, with the result.
    pub cost: String,
    /// The basket's name and number.
    pub basket: String,
    /// The basket's page.
    pub basket_href: String,
    /// The day the basket was created.
    pub basket_created: String,
    /// The library that manages the basket.
    pub branch: String,
    /// The budget.
    pub budget: String,
    /// The fund.
    pub fund: String,
    /// How many claims.
    pub claims: usize,
    /// The last claim's day; empty without claims.
    pub claimed: String,
    /// The internal note.
    pub note: String,
    /// The note for the vendor.
    pub vendor_note: String,
    /// The ISBN.
    pub isbn: String,
}

/// `GET /equipe/aquisicao/pedidos-atrasados` (items 5 and 6).
#[derive(Template)]
#[template(path = "staff_late_orders.html")]
pub struct StaffLateOrders<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did, or why the filter was refused.
    pub notices: Vec<Notice>,
    /// The delay as typed.
    pub delay: String,
    /// The first expected day as typed.
    pub from: String,
    /// The last expected day as typed.
    pub to: String,
    /// The vendors with late lines, by name.
    pub vendors: Vec<LateVendorChoice>,
    /// The late lines.
    pub rows: Vec<LateOrderRow>,
    /// Copies ordered on the lines listed.
    pub total_quantity: u64,
    /// The cost still to receive on the lines listed.
    pub total: String,
    /// Whether the staff member may change expected dates (basket management).
    pub changes_dates: bool,
    /// The filter as a query string, for the forms to come back to the same list.
    pub filter: String,
    /// With a vendor chosen, the address that lists its lines all ticked (item 5).
    pub tick_all: Option<String>,
    /// Whether the library can e-mail claims (item 12).
    pub can_claim: bool,
}
