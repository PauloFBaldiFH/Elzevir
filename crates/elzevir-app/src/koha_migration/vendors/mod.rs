// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's vendors for the switch: `aqbooksellers`, `aqcontacts` and
//! `aqbookseller_aliases` read and fitted to the rules of the registry and of acquisitions
//! (docs/specs/acquisitions/vendors.md, items 13 and 25).
//!
//! What Koha allows and the registry does not is fitted, never refused, and counted, so
//! one odd contact does not keep a vendor out. The report names vendors only by Koha
//! number: a contact's name or address is personal data and stays out of it.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::{
    Contact, MAX_CONTACT_TEXT, MAX_CONTACTS, MAX_EMAIL, MAX_NAME, MAX_NOTES, Vendor,
};
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};

mod contracts;
mod purchasing;

pub use contracts::{ContractsRead, KohaContract, KohaContractRow};
pub use purchasing::{KohaAliasRow, KohaPurchasingRow, KohaVendorExtras, PurchasingRead};

/// A row of `aqbooksellers` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaVendorRow {
    /// `id`, Koha's key.
    pub id: u64,
    /// `name`.
    pub name: Option<String>,
    /// `notes`.
    pub notes: Option<String>,
    /// `active` is 1; `NULL` and 0 are inactive, as Koha's vendor list shows them.
    pub active: bool,
    /// The acquisitions columns (item 25).
    pub purchasing: KohaPurchasingRow,
}

/// A row of `aqcontacts` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaContactRow {
    /// `id`, Koha's key and the contacts' order.
    pub id: u64,
    /// `booksellerid`, its vendor.
    pub vendor: u64,
    /// The contact's fields, as written; flags as Koha has them.
    pub contact: Contact,
}

/// A Koha vendor, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaVendor {
    /// Koha's `id`, kept at the edge.
    pub koha_id: u64,
    /// The vendor with its contacts, fitted to items 1 to 4 and 14 to 20, without its
    /// currencies.
    pub vendor: Vendor,
    /// The name of the currency of its list prices (`listprice`), which the writer looks
    /// up among the currencies the currency switch kept (item 25.2).
    #[serde(default)]
    pub list_currency: Option<String>,
    /// The name of the currency of its invoices (`invoiceprice`).
    #[serde(default)]
    pub invoice_currency: Option<String>,
    /// Its contracts, fitted to item 21 (item 25.6).
    #[serde(default)]
    pub contracts: Vec<KohaContract>,
}

impl KohaVendor {
    /// The acquisitions fields of a vendor an earlier switch brought, `stored`, with each
    /// empty one taken from `koha` (these fields with the currencies the writer found), and
    /// its other names when it has none (item 25); the tax flags only when the vendor has
    /// no acquisitions fields yet (`fresh`, a vendor of task 10.4). `None` when Koha fills
    /// nothing.
    #[must_use]
    pub fn filled(stored: &Purchasing, koha: &Purchasing, fresh: bool) -> Option<Purchasing> {
        let text = |kept: &String, other: &String| {
            if kept.is_empty() {
                other.clone()
            } else {
                kept.clone()
            }
        };
        let list = |kept: &Vec<String>, other: &Vec<String>| {
            if kept.is_empty() {
                other.clone()
            } else {
                kept.clone()
            }
        };
        let filled = Purchasing {
            postal_address: text(&stored.postal_address, &koha.postal_address),
            physical_address: text(&stored.physical_address, &koha.physical_address),
            phone: text(&stored.phone, &koha.phone),
            fax: text(&stored.fax, &koha.fax),
            website: text(&stored.website, &koha.website),
            account_number: text(&stored.account_number, &koha.account_number),
            kind: text(&stored.kind, &koha.kind),
            list_currency: stored.list_currency.or(koha.list_currency),
            invoice_currency: stored.invoice_currency.or(koha.invoice_currency),
            list_includes_tax: if fresh {
                koha.list_includes_tax
            } else {
                stored.list_includes_tax
            },
            invoice_includes_tax: if fresh {
                koha.invoice_includes_tax
            } else {
                stored.invoice_includes_tax
            },
            tax_rate: stored.tax_rate.or(koha.tax_rate),
            discount: stored.discount.or(koha.discount),
            delivery_days: stored.delivery_days.or(koha.delivery_days),
            payment_methods: list(&stored.payment_methods, &koha.payment_methods),
            other_names: list(&stored.other_names, &koha.other_names),
        };
        (fresh || filled != *stored).then_some(filled)
    }

    /// How many of its contacts carry a fax or an acquisitions flag, which a vendor an
    /// earlier switch brought does not get (item 25).
    #[must_use]
    pub fn contacts_with_acquisitions(&self) -> usize {
        self.vendor
            .contacts
            .iter()
            .filter(|contact| {
                !contact.fax.is_empty()
                    || contact.orders
                    || contact.acquisitions_claims
                    || contact.acquisitions_primary
            })
            .count()
    }
}

/// The vendors of one switch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaVendorsBatch {
    /// The vendors, by Koha number.
    pub vendors: Vec<KohaVendor>,
}

/// What the switch fitted or left out, by count and Koha vendor number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VendorsRead {
    /// Vendors without a name, left out.
    pub nameless: Vec<u64>,
    /// Names cut to 200 characters.
    pub names_cut: usize,
    /// Vendor and contact notes cut to 2,000 characters.
    pub notes_cut: usize,
    /// Contact texts cut to their limit.
    pub texts_cut: usize,
    /// Contact addresses item 2 does not accept, left off, by vendor.
    pub emails_left: BTreeMap<u64, usize>,
    /// Claims flags of contacts without an address, left off.
    pub claims_left: usize,
    /// Primary-for-serials flags after the vendor's first, left off.
    pub primaries_left: usize,
    /// Contacts after the 50th of their vendor, left out.
    pub contacts_over: usize,
    /// Contacts left with nothing, which do not come (item 3).
    pub contacts_empty: usize,
    /// Contacts whose vendor is not in the dump.
    pub contacts_orphan: usize,
    /// Orders and acquisitions claims flags of contacts without an address, left off
    /// (item 25.5).
    pub acquisitions_flags_left: usize,
    /// Primary-for-acquisitions flags after the vendor's first, left off.
    pub acquisitions_primaries_left: usize,
    /// What fitting the acquisitions columns and aliases did (item 25).
    pub purchasing: PurchasingRead,
    /// What fitting the contracts did (item 25.6).
    pub contracts: ContractsRead,
}

fn flag(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value != "0")
}

/// Reads `aqbooksellers` and `aqcontacts` into the plan, by Koha number.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    plan.vendors = rows(Table::Vendors)
        .iter()
        .filter_map(|row| {
            Some(KohaVendorRow {
                id: number(text(row, "id").as_deref())?,
                name: text(row, "name"),
                notes: text(row, "notes"),
                active: text(row, "active").is_some_and(|value| value == "1"),
                purchasing: purchasing::purchasing_row(row),
            })
        })
        .collect();
    plan.vendors.sort_by_key(|row| row.id);
    plan.vendor_contacts = rows(Table::VendorContacts)
        .iter()
        .filter_map(|row| {
            let texts = |column| text(row, column).unwrap_or_default();
            Some(KohaContactRow {
                id: number(text(row, "id").as_deref())?,
                vendor: number(text(row, "booksellerid").as_deref())?,
                contact: Contact {
                    name: texts("name"),
                    position: texts("position"),
                    phone: texts("phone"),
                    other_phone: texts("altphone"),
                    email: texts("email"),
                    notes: texts("notes"),
                    serial_claims: flag(row, "claimissues"),
                    serials_primary: flag(row, "serialsprimary"),
                    fax: texts("fax"),
                    orders: flag(row, "orderacquisition"),
                    acquisitions_claims: flag(row, "claimacquisition"),
                    acquisitions_primary: flag(row, "acqprimary"),
                },
            })
        })
        .collect();
    plan.vendor_contacts.sort_by_key(|row| row.id);
    purchasing::read_extras(tables, plan);
    contracts::read(tables, plan);
}

/// The text cut to `most` characters, counting the cut.
fn cut(text: &str, most: usize, count: &mut usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    *count += 1;
    text.chars()
        .take(most)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

impl KohaPlan {
    /// The vendors that come, fitted to the registry's rules, and what was fitted or left
    /// out (item 13).
    #[must_use]
    pub fn vendors_batch(&self) -> (KohaVendorsBatch, VendorsRead) {
        let mut read = VendorsRead::default();
        let numbers: BTreeSet<u64> = self.vendors.iter().map(|row| row.id).collect();
        let mut contacts: BTreeMap<u64, Vec<&KohaContactRow>> = BTreeMap::new();
        for row in &self.vendor_contacts {
            if numbers.contains(&row.vendor) {
                contacts.entry(row.vendor).or_default().push(row);
            } else {
                read.contacts_orphan += 1;
            }
        }
        let mut aliases: BTreeMap<u64, Vec<&KohaAliasRow>> = BTreeMap::new();
        for row in &self.vendor_extras.aliases {
            if numbers.contains(&row.vendor) {
                aliases.entry(row.vendor).or_default().push(row);
            } else {
                read.purchasing.aliases_orphan += 1;
            }
        }
        let mut vendor_contracts: BTreeMap<u64, Vec<&KohaContractRow>> = BTreeMap::new();
        for row in &self.vendor_extras.contracts {
            if numbers.contains(&row.vendor) {
                vendor_contracts.entry(row.vendor).or_default().push(row);
            } else {
                read.contracts.orphan += 1;
            }
        }
        let mut batch = KohaVendorsBatch::default();
        for row in &self.vendors {
            let own_contracts = vendor_contracts.remove(&row.id).unwrap_or_default();
            let own = contacts.remove(&row.id).unwrap_or_default();
            let own_aliases = aliases.remove(&row.id).unwrap_or_default();
            let Some(name) = &row.name else {
                read.nameless.push(row.id);
                continue;
            };
            let name = cut(name, MAX_NAME, &mut read.names_cut);
            let purchasing = self.vendor_extras.purchasing(
                &name,
                &row.purchasing,
                &own_aliases,
                &mut read.purchasing,
            );
            let vendor = Vendor {
                name,
                active: row.active,
                notes: cut(
                    row.notes.as_deref().unwrap_or_default(),
                    MAX_NOTES,
                    &mut read.notes_cut,
                ),
                contacts: fitted_contacts(row.id, &own, &mut read),
                purchasing,
            };
            batch.vendors.push(KohaVendor {
                koha_id: row.id,
                vendor,
                list_currency: row.purchasing.list_price.clone(),
                invoice_currency: row.purchasing.invoice_price.clone(),
                contracts: contracts::fitted(&own_contracts, &mut read.contracts),
            });
        }
        (batch, read)
    }
}

/// A vendor's contacts, in Koha's order, fitted to items 2 to 4 and 20.
fn fitted_contacts(vendor: u64, rows: &[&KohaContactRow], read: &mut VendorsRead) -> Vec<Contact> {
    let mut contacts = Vec::new();
    let (mut primary, mut acquisitions_primary) = (false, false);
    for row in rows {
        let mut contact = fitted(vendor, &row.contact, read);
        if contact.serials_primary && primary {
            contact.serials_primary = false;
            read.primaries_left += 1;
        }
        if contact.acquisitions_primary && acquisitions_primary {
            contact.acquisitions_primary = false;
            read.acquisitions_primaries_left += 1;
        }
        if contact.is_empty() {
            read.contacts_empty += 1;
        } else if contacts.len() == MAX_CONTACTS {
            read.contacts_over += 1;
        } else {
            primary |= contact.serials_primary;
            acquisitions_primary |= contact.acquisitions_primary;
            contacts.push(contact);
        }
    }
    contacts
}

/// One contact with its texts cut, an address item 2 refuses and a claims flag without an
/// address left off.
fn fitted(vendor: u64, koha: &Contact, read: &mut VendorsRead) -> Contact {
    let mut short = |text: &str| cut(text, MAX_CONTACT_TEXT, &mut read.texts_cut);
    let mut contact = Contact {
        name: short(&koha.name),
        position: short(&koha.position),
        phone: short(&koha.phone),
        other_phone: short(&koha.other_phone),
        fax: short(&koha.fax),
        email: koha.email.clone(),
        notes: cut(&koha.notes, MAX_NOTES, &mut read.notes_cut),
        ..koha.clone()
    };
    if !contact.email.is_empty()
        && (contact.email.chars().count() > MAX_EMAIL || !Contact::accepts_email(&contact.email))
    {
        contact.email.clear();
        *read.emails_left.entry(vendor).or_default() += 1;
    }
    if contact.serial_claims && contact.email.is_empty() {
        contact.serial_claims = false;
        read.claims_left += 1;
    }
    if contact.email.is_empty() {
        for flag in [&mut contact.orders, &mut contact.acquisitions_claims] {
            read.acquisitions_flags_left += usize::from(*flag);
            *flag = false;
        }
    }
    contact
}

#[cfg(test)]
mod tests;
