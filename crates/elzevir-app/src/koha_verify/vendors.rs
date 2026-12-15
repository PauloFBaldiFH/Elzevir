// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendors and their contracts, by Koha number (docs/specs/acquisitions/vendors.md,
//! item 26).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::contract::Contract;
use elzevir_domain::acquisitions::currency::{CurrencyCode, CurrencyState};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::{Contact, Vendor};

use super::{Cause, Footprint, Table, TableCheck, Unexplained, extras, sorted};
use crate::koha_migration::{KohaPlan, KohaVendor};

/// A contract as the Elzevir holds it, with its vendor's Koha number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundContract {
    /// The Koha number of its vendor, when the vendor came from Koha.
    pub vendor: Option<String>,
    /// The contract.
    pub contract: Contract,
}

/// The code a Koha currency name became, unless archived, as the writer looks it up.
fn code(found: &Footprint, koha_name: Option<&str>) -> Option<CurrencyCode> {
    let currency = found.currencies.get(koha_name?)?;
    (currency.state != CurrencyState::Archived).then_some(currency.code)
}

/// The columns where `stored` differs from what the switch brings.
fn purchasing_columns(stored: &Purchasing, expected: &Purchasing) -> Vec<&'static str> {
    let columns = [
        ("postal", stored.postal_address == expected.postal_address),
        (
            "address1",
            stored.physical_address == expected.physical_address,
        ),
        ("phone", stored.phone == expected.phone),
        ("fax", stored.fax == expected.fax),
        ("url", stored.website == expected.website),
        (
            "accountnumber",
            stored.account_number == expected.account_number,
        ),
        ("type", stored.kind == expected.kind),
        ("listprice", stored.list_currency == expected.list_currency),
        (
            "invoiceprice",
            stored.invoice_currency == expected.invoice_currency,
        ),
        (
            "listincgst",
            stored.list_includes_tax == expected.list_includes_tax,
        ),
        (
            "invoiceincgst",
            stored.invoice_includes_tax == expected.invoice_includes_tax,
        ),
        ("tax_rate", stored.tax_rate == expected.tax_rate),
        ("discount", stored.discount == expected.discount),
        (
            "deliverytime",
            stored.delivery_days == expected.delivery_days,
        ),
        (
            "payment_method",
            stored.payment_methods == expected.payment_methods,
        ),
        (
            "aqbookseller_aliases",
            stored.other_names == expected.other_names,
        ),
    ];
    columns
        .into_iter()
        .filter_map(|(column, same)| (!same).then_some(column))
        .collect()
}

/// The contacts without their acquisitions fields, as a vendor an earlier switch brought
/// keeps them (item 25).
fn without_acquisitions(contacts: &[Contact]) -> Vec<Contact> {
    contacts
        .iter()
        .map(|contact| Contact {
            fax: String::new(),
            orders: false,
            acquisitions_claims: false,
            acquisitions_primary: false,
            ..contact.clone()
        })
        .collect()
}

/// Compares one vendor the switch brings with the one stored under its Koha number.
fn compare(
    check: &mut TableCheck,
    number: &str,
    kept: &KohaVendor,
    stored: &Vendor,
    found: &Footprint,
) {
    let mut expected = kept.vendor.purchasing.clone();
    expected.list_currency = code(found, kept.list_currency.as_deref());
    expected.invoice_currency = code(found, kept.invoice_currency.as_deref());
    let mut columns = Vec::new();
    if stored.name != kept.vendor.name {
        columns.push("name");
    }
    if stored.active != kept.vendor.active {
        columns.push("active");
    }
    if stored.notes != kept.vendor.notes {
        columns.push("notes");
    }
    columns.extend(purchasing_columns(&stored.purchasing, &expected));
    if stored.contacts != kept.vendor.contacts {
        if without_acquisitions(&stored.contacts) == without_acquisitions(&kept.vendor.contacts)
            && stored.contacts == without_acquisitions(&stored.contacts)
        {
            check.explain(Cause::ContactsKept, number);
        } else {
            columns.push("aqcontacts");
        }
    }
    for column in columns {
        check.differ(number, Unexplained::Field(column));
    }
}

/// Compares each vendor the dump brings with the one the switch wrote under its Koha
/// number: the registry's fields, the acquisitions fields as item 25 fits them, and the
/// contacts (item 26).
#[must_use]
pub fn vendors(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Vendors);
    let (batch, read) = plan.vendors_batch();
    let kept: BTreeMap<String, &KohaVendor> = batch
        .vendors
        .iter()
        .map(|vendor| (vendor.koha_id.to_string(), vendor))
        .collect();
    let nameless: BTreeSet<String> = read.nameless.iter().map(u64::to_string).collect();
    let mut seen = BTreeSet::new();
    for row in &plan.vendors {
        let number = row.id.to_string();
        check.in_dump += 1;
        if nameless.contains(&number) {
            check.explain(Cause::VendorNameless, &number);
            continue;
        }
        let Some(stored) = found.vendors.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        if let Some(expected) = kept.get(&number) {
            compare(&mut check, &number, expected, stored, found);
        }
        seen.insert(number);
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.vendors.iter(), &seen);
    sorted(check)
}

/// Compares each contract the dump brings with the one the switch wrote under its Koha
/// number: name, description, days and vendor, as item 25.6 fits them (item 26).
#[must_use]
pub fn contracts(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Contracts);
    let (batch, read) = plan.vendors_batch();
    let mut expected = BTreeMap::new();
    for vendor in &batch.vendors {
        for kept in &vendor.contracts {
            expected.insert(kept.koha_id.to_string(), (vendor.koha_id.to_string(), kept));
        }
    }
    let without_days: BTreeSet<String> = read
        .contracts
        .without_days
        .iter()
        .map(u64::to_string)
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.vendor_extras.contracts {
        let number = row.id.to_string();
        check.in_dump += 1;
        if without_days.contains(&number) {
            check.explain(Cause::ContractWithoutDays, &number);
            continue;
        }
        let Some((vendor, kept)) = expected.get(&number) else {
            check.explain(Cause::VendorLeftOut, &number);
            continue;
        };
        let Some(stored) = found.contracts.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        seen.insert(number.clone());
        let draft = &kept.contract;
        let columns = [
            ("contractname", stored.contract.name == draft.name),
            (
                "contractdescription",
                stored.contract.description == draft.description,
            ),
            (
                "contractstartdate",
                Some(stored.contract.start) == draft.start,
            ),
            ("contractenddate", Some(stored.contract.end) == draft.end),
            ("booksellerid", stored.vendor.as_ref() == Some(vendor)),
        ];
        for (column, same) in columns {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.contracts.iter(), &seen);
    sorted(check)
}
