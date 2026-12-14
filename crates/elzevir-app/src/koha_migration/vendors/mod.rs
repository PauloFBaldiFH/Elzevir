// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's vendors for the switch: `aqbooksellers` and `aqcontacts` read and fitted to the
//! rules of the registry (docs/specs/acquisitions/vendors.md, item 13).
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

/// The columns of `aqbooksellers` the Elzevir holds only from task 11.2 on, counted.
const LATER_VENDOR_COLUMNS: &[&str] = &[
    "address1",
    "address2",
    "address3",
    "address4",
    "phone",
    "accountnumber",
    "type",
    "postal",
    "url",
    "listprice",
    "invoiceprice",
    "gstreg",
    "listincgst",
    "invoiceincgst",
    "tax_rate",
    "discount",
    "fax",
    "deliverytime",
    "external_id",
    "payment_method",
];

/// The columns of `aqcontacts` the Elzevir holds only from task 11.2 on, counted.
const LATER_CONTACT_COLUMNS: &[&str] =
    &["fax", "orderacquisition", "claimacquisition", "acqprimary"];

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
    /// Whether a column held from task 11.2 on has a value.
    pub later: bool,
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
    /// Whether a column held from task 11.2 on has a value.
    pub later: bool,
}

/// A Koha vendor, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaVendor {
    /// Koha's `id`, kept at the edge.
    pub koha_id: u64,
    /// The vendor with its contacts, fitted to items 1 to 4.
    pub vendor: Vendor,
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
    /// Vendors with a field held from task 11.2 on.
    pub vendors_later: usize,
    /// Contacts with a fax or an acquisitions flag, held from task 11.2 on.
    pub contacts_later: usize,
}

/// Whether a cell holds a value worth counting: not empty and not a zero.
fn is_set(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| !value.trim_matches(['0', '.', '-']).is_empty())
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
                later: LATER_VENDOR_COLUMNS
                    .iter()
                    .any(|column| is_set(row, column)),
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
                    // The acquisitions columns are counted in `later` until the switch
                    // brings them (vendors.md, item 25).
                    ..Contact::default()
                },
                later: LATER_CONTACT_COLUMNS
                    .iter()
                    .any(|column| is_set(row, column)),
            })
        })
        .collect();
    plan.vendor_contacts.sort_by_key(|row| row.id);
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
        let mut batch = KohaVendorsBatch::default();
        for row in &self.vendors {
            read.vendors_later += usize::from(row.later);
            let own = contacts.remove(&row.id).unwrap_or_default();
            read.contacts_later += own.iter().filter(|contact| contact.later).count();
            let Some(name) = &row.name else {
                read.nameless.push(row.id);
                continue;
            };
            let vendor = Vendor {
                name: cut(name, MAX_NAME, &mut read.names_cut),
                active: row.active,
                notes: cut(
                    row.notes.as_deref().unwrap_or_default(),
                    MAX_NOTES,
                    &mut read.notes_cut,
                ),
                contacts: fitted_contacts(row.id, &own, &mut read),
                // Counted in `later` until the switch brings them (vendors.md, item 25).
                purchasing: Purchasing::default(),
            };
            batch.vendors.push(KohaVendor {
                koha_id: row.id,
                vendor,
            });
        }
        (batch, read)
    }
}

/// A vendor's contacts, in Koha's order, fitted to items 2 to 4.
fn fitted_contacts(vendor: u64, rows: &[&KohaContactRow], read: &mut VendorsRead) -> Vec<Contact> {
    let mut contacts = Vec::new();
    let mut primary = false;
    for row in rows {
        let mut contact = fitted(vendor, &row.contact, read);
        if contact.serials_primary && primary {
            contact.serials_primary = false;
            read.primaries_left += 1;
        }
        if contact.is_empty() {
            read.contacts_empty += 1;
        } else if contacts.len() == MAX_CONTACTS {
            read.contacts_over += 1;
        } else {
            primary |= contact.serials_primary;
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
    contact
}

#[cfg(test)]
mod tests;
