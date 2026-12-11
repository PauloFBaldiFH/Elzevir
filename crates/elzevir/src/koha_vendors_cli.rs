// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendors of `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/vendors.md, item 13).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, VendorsRead};
use elzevir_app::vendors::{VendorCommand, VendorOutput};
use elzevir_store::ElzevirStore;

/// What writing the vendors did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct VendorsDone {
    /// Vendors added.
    pub(crate) vendors: usize,
    /// Contacts they came with.
    pub(crate) contacts: usize,
    /// Vendors an earlier switch brought, left as they are.
    pub(crate) again: usize,
}

/// The vendors, one command each, before the serial subscriptions that name them.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(VendorsDone, VendorsRead), String> {
    let (batch, read) = plan.vendors_batch();
    let mut done = VendorsDone::default();
    for vendor in batch.vendors {
        let contacts = vendor.vendor.contacts.len();
        let answer = store
            .submit(WriteCommand::Vendors(VendorCommand::MigrateKoha(Box::new(
                vendor,
            ))))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Vendors(VendorOutput::Switched { again, .. }) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        if again {
            done.again += 1;
        } else {
            done.vendors += 1;
            done.contacts += contacts;
        }
    }
    Ok((done, read))
}

/// Koha numbers, joined by commas.
fn numbers(ids: impl IntoIterator<Item = u64>) -> String {
    ids.into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The report: counts, and the Koha numbers of the vendors that need a look. A
/// contact's name or address never appears (item 13).
pub(crate) fn report(done: &VendorsDone, read: &VendorsRead) -> String {
    let mut text = format!(
        "vendors: {} brought with {} contacts, {} already here\n",
        done.vendors, done.contacts, done.again
    );
    let emails: usize = read.emails_left.values().sum();
    let counts = [
        (read.names_cut, "vendor names cut to 200 characters"),
        (
            read.notes_cut,
            "vendor and contact notes cut to 2,000 characters",
        ),
        (read.texts_cut, "contact texts cut to 100 characters"),
        (
            read.claims_left,
            "contacts receiving serial claims without a valid address, flag left off",
        ),
        (
            read.primaries_left,
            "second contacts primary for serials, flag left off",
        ),
        (
            read.contacts_over,
            "contacts after a vendor's 50th, left out",
        ),
        (read.contacts_empty, "contacts left with nothing, left out"),
        (
            read.contacts_orphan,
            "contacts whose vendor is not in the dump, left out",
        ),
        (
            read.vendors_later,
            "vendors with addresses, phone, website, prices or other acquisitions fields, kept from task 11.2 on",
        ),
        (
            read.contacts_later,
            "contacts with a fax or acquisitions flags, kept from task 11.2 on",
        ),
    ];
    // Writing to a String cannot fail.
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    if emails > 0 {
        writeln!(
            text,
            "contact addresses not accepted, left off: {emails}, of vendors {}",
            numbers(read.emails_left.keys().copied())
        )
        .unwrap_or_default();
    }
    if !read.nameless.is_empty() {
        writeln!(
            text,
            "vendors without a name, left out: {}",
            numbers(read.nameless.iter().copied())
        )
        .unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn the_report_counts_and_names_vendors_by_number_only() {
        let done = VendorsDone {
            vendors: 3,
            contacts: 7,
            again: 1,
        };
        let read = VendorsRead {
            nameless: vec![4, 9],
            emails_left: BTreeMap::from([(2, 2), (5, 1)]),
            claims_left: 1,
            contacts_later: 2,
            ..VendorsRead::default()
        };
        assert_eq!(
            report(&done, &read),
            "vendors: 3 brought with 7 contacts, 1 already here\n\
             contacts receiving serial claims without a valid address, flag left off: 1\n\
             contacts with a fax or acquisitions flags, kept from task 11.2 on: 2\n\
             contact addresses not accepted, left off: 3, of vendors 2, 5\n\
             vendors without a name, left out: 4, 9\n"
        );
    }
}
