// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendors of `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/vendors.md, items 13 and 25).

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
    /// Of those, vendors whose empty acquisitions fields Koha filled (item 25).
    pub(crate) filled: usize,
    /// Koha contacts with a fax or acquisitions flags of those vendors, whose contacts
    /// stayed as they were.
    pub(crate) contacts_kept: usize,
    /// Currency names the currency switch did not keep, or kept archived, left empty.
    pub(crate) currencies_left: usize,
    /// Payment methods added to the library's list.
    pub(crate) methods_added: usize,
    /// Contracts brought (item 25.6).
    pub(crate) contracts: usize,
    /// Items whose source, a vendor's Koha number, became its name.
    pub(crate) sources_named: usize,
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
        let WriteOutput::Vendors(VendorOutput::Switched { again, fitted, .. }) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.currencies_left += fitted.currencies_left;
        done.methods_added += fitted.methods_added;
        done.contracts += fitted.contracts_added;
        if again {
            done.again += 1;
            done.filled += usize::from(fitted.filled);
            done.contacts_kept += fitted.contacts_kept;
        } else {
            done.vendors += 1;
            done.contacts += contacts;
        }
    }
    let answer = store
        .submit(WriteCommand::Vendors(VendorCommand::NameItemSources))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    if let WriteOutput::Vendors(VendorOutput::ItemSourcesNamed(named)) = answer {
        done.sources_named = named;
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

/// The counts of the acquisitions fields (item 25), before the registry's.
fn acquisitions_counts(done: &VendorsDone, read: &VendorsRead) -> Vec<(usize, &'static str)> {
    let fitted = &read.purchasing;
    vec![
        (
            done.filled,
            "vendors already here whose empty acquisitions fields were filled",
        ),
        (
            done.contacts_kept,
            "contacts with a fax or acquisitions flags of vendors already here, contacts kept as they were",
        ),
        (
            done.currencies_left,
            "list or invoice currencies the currency switch did not bring or archived, left empty",
        ),
        (done.methods_added, "payment methods added to the list"),
        (done.contracts, "contracts brought"),
        (
            done.sources_named,
            "items whose source was a vendor's number in Koha, given its name",
        ),
        (
            read.contracts.names_cut,
            "contract names cut to 50 characters",
        ),
        (
            read.contracts.names_given,
            "contracts without a name, named Contract and their Koha number",
        ),
        (
            read.contracts.descriptions_cut,
            "contract descriptions cut to 2,000 characters",
        ),
        (
            read.contracts.days_given,
            "contracts with one day missing, given the other",
        ),
        (
            read.contracts.ends_moved,
            "contracts ending before they start, ended on their start day",
        ),
        (
            read.contracts.orphan,
            "contracts whose vendor is not in the dump, left out",
        ),
        (
            fitted.texts_cut,
            "addresses, phones, websites, account numbers and types cut to their limit",
        ),
        (
            fitted.tax_rates_left,
            "tax rates over 99.99% or unreadable, left empty",
        ),
        (
            fitted.discounts_left,
            "negative or unreadable discounts, left empty",
        ),
        (
            fitted.delivery_left,
            "delivery times outside 0 to 999 days, left empty",
        ),
        (
            fitted.methods_unknown,
            "payment method codes without a VENDOR_PAYMENT_METHOD value, brought as written",
        ),
        (fitted.methods_cut, "payment methods cut to 100 characters"),
        (
            fitted.methods_over,
            "payment methods after a vendor's 50th, left off",
        ),
        (
            fitted.aliases_left,
            "aliases empty or equal to the name or to an earlier alias, left off",
        ),
        (fitted.aliases_cut, "aliases cut to 200 characters"),
        (
            fitted.aliases_over,
            "aliases after a vendor's 50th, left off",
        ),
        (
            fitted.aliases_orphan,
            "aliases whose vendor is not in the dump, left out",
        ),
        (fitted.gstreg, "vendors with gstreg set, not brought"),
        (
            fitted.external_ids,
            "vendors with an external_id, not brought",
        ),
        (
            read.acquisitions_flags_left,
            "orders or acquisitions claims flags of contacts without a valid address, left off",
        ),
        (
            read.acquisitions_primaries_left,
            "second contacts primary for acquisitions, flag left off",
        ),
    ]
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
    ];
    // Writing to a String cannot fail.
    for (count, what) in acquisitions_counts(done, read).into_iter().chain(counts) {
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
    if !read.contracts.without_days.is_empty() {
        writeln!(
            text,
            "contracts without a start or end day, left out: {}",
            numbers(read.contracts.without_days.iter().copied())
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

    use elzevir_app::koha_migration::PurchasingRead;

    use super::*;

    #[test]
    fn the_report_counts_and_names_vendors_by_number_only() {
        let done = VendorsDone {
            vendors: 3,
            contacts: 7,
            again: 1,
            filled: 1,
            methods_added: 2,
            ..VendorsDone::default()
        };
        let read = VendorsRead {
            nameless: vec![4, 9],
            emails_left: BTreeMap::from([(2, 2), (5, 1)]),
            claims_left: 1,
            purchasing: PurchasingRead {
                aliases_left: 2,
                ..PurchasingRead::default()
            },
            ..VendorsRead::default()
        };
        assert_eq!(
            report(&done, &read),
            "vendors: 3 brought with 7 contacts, 1 already here\n\
             vendors already here whose empty acquisitions fields were filled: 1\n\
             payment methods added to the list: 2\n\
             aliases empty or equal to the name or to an earlier alias, left off: 2\n\
             contacts receiving serial claims without a valid address, flag left off: 1\n\
             contact addresses not accepted, left off: 3, of vendors 2, 5\n\
             vendors without a name, left out: 4, 9\n"
        );
    }
}
