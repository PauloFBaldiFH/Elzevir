// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's vendors written by the switch (docs/specs/acquisitions/vendors.md, item 13,
//! tests 14 and 17), with fictional vendors and contacts, some of them stored by Koha's
//! own code on the oracle (`tools/koha-parity/vendors_switch.pl`).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const ORACLE: &str = include_str!("data/koha-vendors-oracle.sql");

/// Vendor 7, active, with three contacts stored out of order; vendor 8 with `active`
/// `NULL` and no contacts.
const VENDORS: &str = "
CREATE TABLE `aqbooksellers` (`id` int, `name` longtext, `notes` longtext,
  `active` tinyint(4), `url` varchar(255));
INSERT INTO `aqbooksellers` VALUES
  (7,'Agência Fictícia','Assinaturas anuais',1,'https://example.org'),
  (8,'Livraria Imaginária',NULL,NULL,NULL);
CREATE TABLE `aqcontacts` (`id` int, `name` varchar(100), `position` varchar(100),
  `phone` varchar(100), `altphone` varchar(100), `fax` varchar(100), `email` varchar(100),
  `notes` longtext, `orderacquisition` tinyint(1), `claimacquisition` tinyint(1),
  `claimissues` tinyint(1), `acqprimary` tinyint(1), `serialsprimary` tinyint(1),
  `booksellerid` int);
INSERT INTO `aqcontacts` VALUES
  (31,'Caio',NULL,NULL,NULL,NULL,NULL,'Só às sextas',0,0,0,0,0,7),
  (29,'Ana','Periódicos','5555-0001','5555-0009',NULL,'ana@example.org',NULL,0,0,1,0,1,7),
  (30,'Bia',NULL,'5555-0002',NULL,NULL,'bia@example.org',NULL,0,0,1,0,0,7);
";

fn the_plan() -> KohaPlan {
    plan(
        format!("{PATRONS}\n{VENDORS}").as_bytes(),
        date(2026, 12, 11),
        &TimeZone::UTC,
    )
    .unwrap()
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// Switches every vendor of the plan, answering each one's number and whether it was
/// already here.
fn switch(store: &ElzevirStore, plan: &KohaPlan) -> Vec<(VendorId, bool)> {
    plan.vendors_batch()
        .0
        .vendors
        .into_iter()
        .map(|vendor| {
            let answer = store
                .submit(WriteCommand::Vendors(VendorCommand::MigrateKoha(Box::new(
                    vendor,
                ))))
                .unwrap()
                .wait()
                .unwrap();
            match answer {
                WriteOutput::Vendors(VendorOutput::Switched { id, again }) => (id, again),
                other => panic!("expected a switched vendor, got {other:?}"),
            }
        })
        .collect()
}

#[test]
fn koha_vendors_come_with_their_contacts_and_come_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let plan = the_plan();
    let first = switch(&store, &plan);
    assert_eq!(first.len(), 2);
    assert!(first.iter().all(|(_, again)| !again));

    let agency = store.vendor(first[0].0).unwrap().unwrap();
    assert_eq!(agency.vendor.name, "Agência Fictícia");
    assert!(agency.vendor.active);
    assert_eq!(agency.vendor.notes, "Assinaturas anuais");
    let names: Vec<&str> = agency
        .vendor
        .contacts
        .iter()
        .map(|contact| contact.name.as_str())
        .collect();
    assert_eq!(names, ["Ana", "Bia", "Caio"]);
    let ana = &agency.vendor.contacts[0];
    assert_eq!(ana.other_phone, "5555-0009");
    assert!(ana.serial_claims && ana.serials_primary);
    assert_eq!(agency.vendor.contacts[2].notes, "Só às sextas");
    let bookshop = store.vendor(first[1].0).unwrap().unwrap();
    assert!(!bookshop.vendor.active);
    assert!(bookshop.vendor.contacts.is_empty());

    // Switching again leaves both as they are.
    let again = switch(&store, &plan);
    assert_eq!(again, [(first[0].0, true), (first[1].0, true)]);
    assert_eq!(store.vendors().unwrap().len(), 2);
}

#[test]
fn a_vendor_deleted_since_the_switch_comes_anew() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let plan = the_plan();
    let first = switch(&store, &plan);
    let (gone, _) = first[1];
    store
        .submit(WriteCommand::Vendors(VendorCommand::Delete {
            id: gone,
            row_version: 1,
        }))
        .unwrap()
        .wait()
        .unwrap();
    // A vendor staff add meanwhile may take the same row number; it is not Koha's.
    let added = store
        .submit(WriteCommand::Vendors(VendorCommand::Add(Vendor {
            name: "Distribuidora Nova".to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing: elzevir_domain::acquisitions::purchasing::Purchasing::default(),
        })))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Vendors(VendorOutput::Saved { id: added, .. }) = added else {
        panic!("expected a saved vendor, got {added:?}")
    };
    let again = switch(&store, &plan);
    assert_eq!(again[0], (first[0].0, true));
    assert!(!again[1].1, "vendor 8 comes anew");
    assert_ne!(again[1].0, added);
    let names: Vec<String> = store
        .vendors()
        .unwrap()
        .into_iter()
        .map(|line| line.name)
        .collect();
    assert_eq!(
        names,
        [
            "Agência Fictícia",
            "Distribuidora Nova",
            "Livraria Imaginária"
        ]
    );
}

#[test]
fn the_vendors_koha_stored_on_the_oracle_switch_as_fitted() {
    let plan = plan(
        format!("{PATRONS}\n{ORACLE}").as_bytes(),
        date(2026, 12, 11),
        &TimeZone::UTC,
    )
    .unwrap();
    let (_, read) = plan.vendors_batch();
    // Koha stored an empty name; its vendor stays out.
    assert_eq!(read.nameless, [4]);
    assert_eq!(read.notes_cut, 1);
    assert_eq!(
        read.emails_left.get(&1),
        Some(&1),
        "two addresses in one field"
    );
    assert_eq!(
        read.claims_left, 2,
        "Bia, whose address is left off, and Dora"
    );
    assert_eq!(read.primaries_left, 1, "Caio");
    assert_eq!(read.contacts_empty, 1, "the contact with only a fax");
    assert_eq!(read.vendors_later, 1, "address, phone and website");
    assert_eq!(
        read.contacts_later, 3,
        "an order flag, a fax, an acquisitions primary"
    );

    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let switched = switch(&store, &plan);
    assert_eq!(switched.len(), 3);
    let read_back = |index: usize| store.vendor(switched[index].0).unwrap().unwrap().vendor;

    let agency = read_back(0);
    assert_eq!(agency.name, "Agencia Ficticia de Periodicos");
    assert!(agency.active);
    assert_eq!(agency.notes, "Assinaturas anuais");
    let contacts: Vec<(&str, &str, bool, bool)> = agency
        .contacts
        .iter()
        .map(|c| {
            (
                c.name.as_str(),
                c.email.as_str(),
                c.serial_claims,
                c.serials_primary,
            )
        })
        .collect();
    assert_eq!(
        contacts,
        [
            ("Ana Ficticia", "ana@example.org", true, true),
            ("Bia Ficticia", "", false, false),
            ("Caio Ficticio", "caio@example.org", false, false),
            ("Dora Ficticia", "", false, false),
        ]
    );
    let ana = &agency.contacts[0];
    assert_eq!(
        (
            ana.position.as_str(),
            ana.phone.as_str(),
            ana.other_phone.as_str()
        ),
        ("Periodicos", "5555-0101", "5555-0109")
    );
    assert_eq!(ana.notes, "Manhas");
    assert_eq!(agency.contacts[3].phone, "5555-0104");

    // `active` left out by Koha's code is `NULL`, which Koha's list shows as inactive.
    let bookshop = read_back(1);
    assert_eq!(bookshop.name, "Livraria Ficticia");
    assert!(!bookshop.active);
    assert!(bookshop.contacts.is_empty());

    let publisher = read_back(2);
    assert!(!publisher.active);
    assert_eq!(publisher.notes, "x".repeat(2_000));
    assert_eq!(publisher.contacts.len(), 1);
    assert_eq!(publisher.contacts[0].email, "edu@example.org");
}
