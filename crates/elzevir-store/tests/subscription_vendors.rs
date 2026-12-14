// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendor a subscription names (docs/specs/acquisitions/vendors.md, item 11, tests 9
//! and 10).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput,
    SubscriptionRefusal, Subscriptions, SubscriptionsError,
};
use elzevir_app::vendors::{
    VendorChangeRefusal, VendorCommand, VendorId, VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const LIBRARIAN: StaffId = StaffId(1);

fn institution() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions'),
                                             (1, 'edit_subscriptions'), (1, 'delete_subscriptions'),
                                             (1, 'vendors');
         INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional journal');",
    )
    .unwrap();
    (dir, store)
}

fn draft(vendor: Option<VendorId>) -> SubscriptionDraft {
    let first = date(2026, 1, 15);
    SubscriptionDraft {
        instance: InstanceId(10),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor,
        frequency: FrequencyId(7),
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    }
}

fn add_vendor(store: &ElzevirStore, name: &str) -> VendorId {
    let vendor = Vendor {
        name: name.to_owned(),
        active: true,
        notes: String::new(),
        contacts: Vec::new(),
        purchasing: elzevir_domain::acquisitions::purchasing::Purchasing::default(),
    };
    match Vendors::change(store, LIBRARIAN, VendorCommand::Add(vendor)) {
        Ok(VendorOutput::Saved { id, .. }) => id,
        other => panic!("expected a saved vendor, got {other:?}"),
    }
}

fn set_active(store: &ElzevirStore, id: VendorId, active: bool) {
    let stored = store.vendor(id).unwrap().unwrap();
    let vendor = Vendor {
        active,
        ..stored.vendor
    };
    let command = VendorCommand::Edit {
        id,
        row_version: stored.row_version,
        vendor,
    };
    Vendors::change(store, LIBRARIAN, command).unwrap();
}

fn delete_vendor(store: &ElzevirStore, id: VendorId) -> Result<(), VendorChangeRefusal> {
    let row_version = store.vendor(id).unwrap().unwrap().row_version;
    match Vendors::change(store, LIBRARIAN, VendorCommand::Delete { id, row_version }) {
        Ok(_) => Ok(()),
        Err(VendorsError::Refused(refusal)) => Err(refusal),
        Err(other) => panic!("unexpected failure: {other}"),
    }
}

fn change(
    store: &ElzevirStore,
    command: SubscriptionCommand,
) -> Result<SubscriptionId, SubscriptionRefusal> {
    match Subscriptions::change(store, LIBRARIAN, command) {
        Ok(SubscriptionOutput::Saved { id, .. }) => Ok(id),
        Ok(SubscriptionOutput::Deleted) => Ok(SubscriptionId(0)),
        Ok(other) => panic!("unexpected answer {other:?}"),
        Err(SubscriptionsError::Refused(refusal)) => Err(refusal),
        Err(other) => panic!("unexpected failure: {other}"),
    }
}

fn create(
    store: &ElzevirStore,
    vendor: Option<VendorId>,
) -> Result<SubscriptionId, SubscriptionRefusal> {
    change(
        store,
        SubscriptionCommand::Create {
            draft: Box::new(draft(vendor)),
        },
    )
}

fn edit(
    store: &ElzevirStore,
    id: SubscriptionId,
    vendor: Option<VendorId>,
) -> Result<SubscriptionId, SubscriptionRefusal> {
    let row_version = store.subscription(id).unwrap().unwrap().row_version;
    change(
        store,
        SubscriptionCommand::Edit {
            id,
            row_version,
            draft: Box::new(draft(vendor)),
            expected_on: None,
        },
    )
}

fn vendor_of(store: &ElzevirStore, id: SubscriptionId) -> Option<VendorId> {
    store.subscription(id).unwrap().unwrap().draft.vendor
}

#[test]
fn a_subscription_keeps_its_vendor_and_can_leave_it() {
    let (_dir, store) = institution();
    let agency = add_vendor(&store, "Agência de periódicos");
    let with = create(&store, Some(agency)).unwrap();
    let without = create(&store, None).unwrap();
    assert_eq!(vendor_of(&store, with), Some(agency));
    assert_eq!(vendor_of(&store, without), None);
    edit(&store, with, None).unwrap();
    assert_eq!(vendor_of(&store, with), None);
    edit(&store, without, Some(agency)).unwrap();
    assert_eq!(vendor_of(&store, without), Some(agency));
}

#[test]
fn an_unknown_vendor_is_refused() {
    let (_dir, store) = institution();
    assert_eq!(
        create(&store, Some(VendorId(99))),
        Err(SubscriptionRefusal::UnknownVendor)
    );
    let id = create(&store, None).unwrap();
    assert_eq!(
        edit(&store, id, Some(VendorId(99))),
        Err(SubscriptionRefusal::UnknownVendor)
    );
    assert_eq!(vendor_of(&store, id), None);
}

#[test]
fn an_inactive_vendor_is_kept_by_its_subscription_but_not_chosen_anew() {
    let (_dir, store) = institution();
    let old = add_vendor(&store, "Livraria antiga");
    let other = add_vendor(&store, "Outra agência");
    let named = create(&store, Some(old)).unwrap();
    let elsewhere = create(&store, Some(other)).unwrap();
    set_active(&store, old, false);
    // The subscription that named it keeps it through an edit.
    edit(&store, named, Some(old)).unwrap();
    assert_eq!(vendor_of(&store, named), Some(old));
    // A new subscription, or one that named another vendor, cannot take it.
    assert_eq!(
        create(&store, Some(old)),
        Err(SubscriptionRefusal::InactiveVendor)
    );
    assert_eq!(
        edit(&store, elsewhere, Some(old)),
        Err(SubscriptionRefusal::InactiveVendor)
    );
    // Once it leaves the inactive vendor, the subscription cannot take it back.
    edit(&store, named, None).unwrap();
    assert_eq!(
        edit(&store, named, Some(old)),
        Err(SubscriptionRefusal::InactiveVendor)
    );
}

#[test]
fn a_vendor_named_by_subscriptions_cannot_be_deleted() {
    let (_dir, store) = institution();
    let agency = add_vendor(&store, "Agência de periódicos");
    let first = create(&store, Some(agency)).unwrap();
    let second = create(&store, Some(agency)).unwrap();
    assert_eq!(
        delete_vendor(&store, agency),
        Err(VendorChangeRefusal::InUse { subscriptions: 2 })
    );
    // Deleting a subscription leaves its vendor.
    let row_version = store.subscription(first).unwrap().unwrap().row_version;
    change(
        &store,
        SubscriptionCommand::Delete {
            id: first,
            row_version,
        },
    )
    .unwrap();
    assert!(store.vendor(agency).unwrap().is_some());
    assert_eq!(
        delete_vendor(&store, agency),
        Err(VendorChangeRefusal::InUse { subscriptions: 1 })
    );
    edit(&store, second, None).unwrap();
    delete_vendor(&store, agency).unwrap();
    assert!(store.vendor(agency).unwrap().is_none());
}
