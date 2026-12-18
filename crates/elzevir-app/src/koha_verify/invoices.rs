// SPDX-License-Identifier: GPL-3.0-or-later
//! The invoices and their adjustments, by Koha number
//! (docs/specs/acquisitions/receiving.md, item 21).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::adjustment::Adjustment;
use elzevir_domain::acquisitions::invoice::Invoice;
use jiff::civil::Date;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, extras, sorted};
use crate::koha_migration::{InvoiceLeftOut, KohaInvoice, KohaPlan};

/// An invoice as the Elzevir holds it, with the Koha numbers of its vendor and shipping
/// fund.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundInvoice {
    /// The Koha number of its vendor, when the vendor came from Koha.
    pub vendor: Option<String>,
    /// Its header.
    pub invoice: Invoice,
    /// The day it was closed.
    pub closed_on: Option<Date>,
    /// The Koha number of its shipping fund, when the fund came from Koha.
    pub shipping_fund: Option<String>,
}

/// An adjustment as the Elzevir holds it, with the Koha numbers of its invoice and fund.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundAdjustment {
    /// The Koha number of its invoice, when the invoice came from Koha.
    pub invoice: Option<String>,
    /// The adjustment.
    pub adjustment: Adjustment,
    /// The Koha number of its fund, when the fund came from Koha.
    pub fund: Option<String>,
}

/// The Koha number of a fund the switch should have linked: none when the dump names
/// none or the fund did not come, which the switch lists.
fn linked_fund(footprint: &Footprint, koha_fund: Option<u64>) -> Option<String> {
    koha_fund
        .map(|number| number.to_string())
        .filter(|number| footprint.funds.contains_key(number))
}

/// Koha numbers, and why the switch leaves each out.
type LeftOut = BTreeMap<String, InvoiceLeftOut>;

/// The invoices the switch brings, by Koha number, and the invoices and adjustments it
/// leaves out.
fn expected(plan: &KohaPlan) -> (BTreeMap<String, KohaInvoice>, LeftOut, LeftOut) {
    let (batch, read) = plan.invoices_batch();
    let invoices = batch
        .invoices
        .into_iter()
        .map(|invoice| (invoice.koha_id.to_string(), invoice))
        .collect();
    let numbered = |left: Vec<(u64, InvoiceLeftOut)>| -> LeftOut {
        left.into_iter()
            .map(|(id, why)| (id.to_string(), why))
            .collect()
    };
    (
        invoices,
        numbered(read.invoices_left),
        numbered(read.adjustments_left),
    )
}

/// Compares each invoice the dump brings with the one the switch wrote under its Koha
/// number: vendor, number, dates, shipping cost and fund, closing day (item 21).
#[must_use]
pub fn invoices(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Invoices);
    let (expected, left, _) = expected(plan);
    let mut seen = BTreeSet::new();
    for row in &plan.invoices.invoices {
        let number = row.id.to_string();
        check.in_dump += 1;
        if let Some(why) = left.get(&number) {
            check.explain(Cause::Invoice(*why), &number);
            continue;
        }
        let Some(kept) = expected.get(&number) else {
            continue;
        };
        let vendor = kept.vendor.to_string();
        if !found.vendors.contains_key(&vendor) {
            check.explain(Cause::VendorLeftOut, &number);
            continue;
        }
        let Some(stored) = found.invoices.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        seen.insert(number.clone());
        let columns = [
            (
                "invoicenumber",
                stored.invoice.number == kept.invoice.number,
            ),
            ("booksellerid", stored.vendor.as_ref() == Some(&vendor)),
            (
                "shipmentdate",
                stored.invoice.shipped_on == kept.invoice.shipped_on,
            ),
            (
                "billingdate",
                stored.invoice.billed_on == kept.invoice.billed_on,
            ),
            ("closedate", stored.closed_on == kept.closed_on),
            (
                "shipmentcost",
                stored.invoice.shipping == kept.invoice.shipping,
            ),
            (
                "shipmentcost_budgetid",
                stored.shipping_fund == linked_fund(found, kept.shipping_fund),
            ),
        ];
        for (column, same) in columns {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.invoices.iter(), &seen);
    sorted(check)
}

/// Compares each adjustment the dump brings with the one the switch wrote under its Koha
/// number: invoice, amount, reason, note, fund and flag (item 21).
#[must_use]
pub fn adjustments(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::InvoiceAdjustments);
    let (expected, _, left) = expected(plan);
    let kept: BTreeMap<String, (&KohaInvoice, usize)> = expected
        .values()
        .flat_map(|invoice| {
            invoice
                .adjustments
                .iter()
                .enumerate()
                .map(move |(at, adjustment)| (adjustment.koha_id.to_string(), (invoice, at)))
        })
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.invoices.adjustments {
        let number = row.id.to_string();
        check.in_dump += 1;
        if let Some(why) = left.get(&number) {
            check.explain(Cause::Invoice(*why), &number);
            continue;
        }
        let Some((invoice, at)) = kept.get(&number) else {
            continue;
        };
        let Some(adjustment) = invoice.adjustments.get(*at) else {
            continue;
        };
        if !found.vendors.contains_key(&invoice.vendor.to_string()) {
            check.explain(Cause::VendorLeftOut, &number);
            continue;
        }
        let Some(stored) = found.adjustments.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        seen.insert(number.clone());
        let wanted = &adjustment.adjustment;
        let columns = [
            (
                "invoiceid",
                stored.invoice.as_deref() == Some(number_of(invoice).as_str()),
            ),
            ("adjustment", stored.adjustment.amount == wanted.amount),
            ("reason", stored.adjustment.reason == wanted.reason),
            ("note", stored.adjustment.note == wanted.note),
            (
                "budget_id",
                stored.fund == linked_fund(found, adjustment.fund),
            ),
            (
                "encumber_open",
                stored.adjustment.encumber_while_open == wanted.encumber_while_open,
            ),
        ];
        for (column, same) in columns {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.adjustments.iter(), &seen);
    sorted(check)
}

/// The Koha number of `invoice`, as `koha_keys` keeps it.
fn number_of(invoice: &KohaInvoice) -> String {
    invoice.koha_id.to_string()
}
