// SPDX-License-Identifier: GPL-3.0-or-later
//! The invoices and their adjustments, by Koha number
//! (docs/specs/acquisitions/receiving.md, item 21).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::adjustment::Adjustment;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::invoice::Invoice;
use elzevir_domain::acquisitions::rate::TaxRate;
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

/// The receipt columns of a line the switch brought, as the Elzevir holds them, with Koha
/// numbers for the parent and invoice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundReceipt {
    /// The Koha number of the line it was split from.
    pub parent: Option<String>,
    /// The day received.
    pub received_on: Option<Date>,
    /// The Koha number of its invoice.
    pub invoice: Option<String>,
    /// The tax rate on receiving.
    pub tax_rate: Option<TaxRate>,
    /// The tax value on receiving.
    pub tax_value: Option<Amount>,
    /// The invoice price.
    pub invoice_price: Option<Amount>,
    /// The code of the invoice price's currency.
    pub invoice_currency: Option<String>,
}

/// Compares the receipt columns of each line of the dump that has any with what the
/// switch wrote for the line under its Koha number: parent, day, invoice, tax on
/// receiving and invoice price (item 21).
#[must_use]
pub fn receipts(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Receipts);
    let (receipts, _) = plan.receipts_batch();
    let mut seen = BTreeSet::new();
    for receipt in &receipts {
        let number = receipt.line.to_string();
        check.in_dump += 1;
        let Some(stored) = found.receipts.get(&number) else {
            check.explain(Cause::LineLeftOut, &number);
            continue;
        };
        let Some(stored) = stored else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        seen.insert(number.clone());
        let parent = receipt
            .parent
            .map(|parent| parent.to_string())
            .filter(|parent| found.receipts.contains_key(parent));
        let invoice = receipt
            .invoice
            .map(|invoice| invoice.to_string())
            .filter(|invoice| found.invoices.contains_key(invoice));
        let currency = receipt
            .invoice_currency
            .as_ref()
            .and_then(|name| found.currencies.get(name))
            .map(|currency| currency.code.to_string());
        let columns = [
            ("parent_ordernumber", stored.parent == parent),
            (
                "datereceived",
                stored.received_on == invoice.as_ref().and(receipt.received_on),
            ),
            ("invoiceid", stored.invoice == invoice),
            ("tax_rate_on_receiving", stored.tax_rate == receipt.tax_rate),
            (
                "tax_value_on_receiving",
                stored.tax_value == receipt.tax_value,
            ),
            (
                "invoice_unitprice",
                stored.invoice_price == receipt.invoice_price,
            ),
            ("invoice_currency", stored.invoice_currency == currency),
        ];
        for (column, same) in columns {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    let written = found
        .receipts
        .iter()
        .filter(|(_, receipt)| receipt.is_some());
    extras(&mut check, written, &seen);
    sorted(check)
}
