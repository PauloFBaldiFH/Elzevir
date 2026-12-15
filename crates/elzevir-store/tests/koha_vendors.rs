// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's vendors written by the switch (docs/specs/acquisitions/vendors.md, items 13 and
//! 25 to 27, tests 14, 17 and 23 to 26), with fictional vendors and contacts, some of them stored by Koha's
//! own code on the oracle (`tools/koha-parity/vendors_switch.pl`).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::currencies::CurrencyCommand;
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::koha_verify::{self, Cause, Unexplained};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, VendorSwitched, Vendors};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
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
                WriteOutput::Vendors(VendorOutput::Switched { id, again, .. }) => (id, again),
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
    // The contact with only a fax comes with it (item 25.5); Bia's order flag goes with
    // her address.
    assert_eq!(read.contacts_empty, 0);
    assert_eq!(read.acquisitions_flags_left, 1);

    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let switched = switch(&store, &plan);
    // Vendors 1, 2, 3, 5 and 6; 5 and 6 are item 27's.
    assert_eq!(switched.len(), 5);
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
            ("", "", false, false),
        ]
    );
    assert_eq!(agency.contacts[4].fax, "5555-0108");
    // The address, phone and website come (item 25.1).
    let fields = &agency.purchasing;
    assert_eq!(
        (
            fields.physical_address.as_str(),
            fields.phone.as_str(),
            fields.website.as_str()
        ),
        ("Rua Ficticia, 1", "5555-0100", "https://example.org")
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
    assert!(publisher.contacts[0].acquisitions_primary);
}

/// Vendor 7 with every acquisitions column, aliases and payment methods; the currency
/// `Real` comes active, `Dolar` archived, and `Peso` is no currency of the dump.
const ACQUISITIONS: &str = "
CREATE TABLE `currency` (`currency` varchar(10), `symbol` varchar(5), `isocode` varchar(5),
  `rate` float(15,5), `active` tinyint(1), `archived` tinyint(1));
INSERT INTO `currency` VALUES ('Real','R$','BRL',1.00000,1,0),
  ('Dolar','US$','USD',0.20000,0,1);
CREATE TABLE `aqbooksellers` (`id` int, `name` longtext, `address1` longtext,
  `phone` varchar(30), `notes` longtext, `active` tinyint(4), `listprice` varchar(10),
  `invoiceprice` varchar(10), `listincgst` tinyint(4), `invoiceincgst` tinyint(4),
  `discount` float(6,4), `deliverytime` int(11), `payment_method` varchar(255));
INSERT INTO `aqbooksellers` VALUES
  (7,'Distribuidora Ficticia','Rua Dois, 20','5555-0100',NULL,1,'Real','Dolar',0,0,
   12.5000,15,'bacs|pix'),
  (8,'Livraria Ficticia',NULL,NULL,NULL,1,'Peso',NULL,1,1,NULL,NULL,'card|PIX');
CREATE TABLE `aqcontacts` (`id` int, `name` varchar(100), `email` varchar(100),
  `orderacquisition` tinyint(1), `acqprimary` tinyint(1), `booksellerid` int);
INSERT INTO `aqcontacts` VALUES (30,'Ana','ana@example.org',1,1,7);
CREATE TABLE `aqbookseller_aliases` (`vendor_alias_id` int, `vendor_id` int,
  `alias` varchar(255));
INSERT INTO `aqbookseller_aliases` VALUES (1,7,'Edicoes Serra');
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'VENDOR_PAYMENT_METHOD','bacs','BACS'),
  (2,'VENDOR_PAYMENT_METHOD','card','Card');
";

fn switch_currencies(store: &ElzevirStore, plan: &KohaPlan) {
    let (batch, _) = plan.currencies_batch(&std::collections::BTreeMap::new());
    store
        .submit(WriteCommand::Currencies(CurrencyCommand::MigrateKoha(
            Box::new(batch),
        )))
        .unwrap()
        .wait()
        .unwrap();
}

/// Switches every vendor, answering what the writer fitted of each.
fn switch_fitted(store: &ElzevirStore, plan: &KohaPlan) -> Vec<(VendorId, bool, VendorSwitched)> {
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
                WriteOutput::Vendors(VendorOutput::Switched { id, again, fitted }) => {
                    (id, again, fitted)
                }
                other => panic!("expected a switched vendor, got {other:?}"),
            }
        })
        .collect()
}

#[test]
fn the_acquisitions_fields_come_with_the_kept_currencies_and_listed_methods() {
    // Item 25 and test 24 of vendors.md.
    let plan = plan(
        format!("{PATRONS}\n{ACQUISITIONS}").as_bytes(),
        date(2026, 12, 14),
        &TimeZone::UTC,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch_currencies(&store, &plan);
    let first = switch_fitted(&store, &plan);
    // The archived invoice currency and the unknown `Peso` are left empty.
    assert_eq!(first[0].2.currencies_left, 1);
    assert_eq!(first[1].2.currencies_left, 1);
    // BACS and pix come to the list with vendor 7; Card with vendor 8, whose `PIX` is
    // already there.
    assert_eq!((first[0].2.methods_added, first[1].2.methods_added), (2, 1));
    let methods: Vec<String> = store
        .payment_methods()
        .unwrap()
        .into_iter()
        .map(|method| method.name)
        .collect();
    assert_eq!(methods, ["BACS", "Card", "pix"]);

    let vendor = store.vendor(first[0].0).unwrap().unwrap().vendor;
    let fields = &vendor.purchasing;
    assert_eq!(
        fields
            .list_currency
            .map(|code| code.as_str().to_owned())
            .as_deref(),
        Some("BRL")
    );
    assert_eq!(fields.invoice_currency, None);
    assert!(!fields.list_includes_tax && !fields.invoice_includes_tax);
    assert_eq!(
        (fields.physical_address.as_str(), fields.delivery_days),
        ("Rua Dois, 20", Some(15))
    );
    assert_eq!(fields.payment_methods, ["BACS", "pix"]);
    assert_eq!(fields.other_names, ["Edicoes Serra"]);
    assert!(vendor.contacts[0].orders && vendor.contacts[0].acquisitions_primary);

    // Switching again adds nothing and fills nothing.
    let again = switch_fitted(&store, &plan);
    assert!(
        again
            .iter()
            .all(|(_, again, fitted)| *again && !fitted.filled)
    );
    assert_eq!(store.payment_methods().unwrap().len(), 3);
}

#[test]
fn a_vendor_brought_before_task_11_2_gets_its_fields_and_keeps_its_contacts() {
    let plan = plan(
        format!("{PATRONS}\n{ACQUISITIONS}").as_bytes(),
        date(2026, 12, 14),
        &TimeZone::UTC,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch_currencies(&store, &plan);
    let first = switch_fitted(&store, &plan);
    let id = first[0].0;
    // As a vendor of task 10.4: no acquisitions fields, a contact without flags, and a
    // phone typed since.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(&format!(
            "DELETE FROM vendor_purchasing WHERE vendor_id = {id};
             DELETE FROM vendor_payment_methods WHERE vendor_id = {id};
             DELETE FROM vendor_other_names WHERE vendor_id = {id};
             DELETE FROM vendor_contact_acquisitions WHERE vendor_id = {id};",
            id = id.0
        ))
        .unwrap();
    let before = store.vendor(id).unwrap().unwrap();
    let mut typed = before.vendor.clone();
    typed.purchasing.phone = "5555-0199".to_owned();
    store
        .submit(WriteCommand::Vendors(VendorCommand::Edit {
            id,
            row_version: before.row_version,
            vendor: typed,
        }))
        .unwrap()
        .wait()
        .unwrap();
    let again = switch_fitted(&store, &plan);
    assert!(again[0].1 && again[0].2.filled);
    assert_eq!(again[0].2.contacts_kept, 1, "Ana's flags stay off");
    let vendor = store.vendor(id).unwrap().unwrap().vendor;
    let fields = &vendor.purchasing;
    // The phone typed in the Elzevir stays; the empty fields are Koha's.
    assert_eq!(fields.phone, "5555-0199");
    assert_eq!(fields.physical_address, "Rua Dois, 20");
    assert_eq!(fields.other_names, ["Edicoes Serra"]);
    assert_eq!(fields.payment_methods, ["BACS", "pix"]);
    assert!(!vendor.contacts[0].orders);
    // A third switch finds nothing empty.
    let third = switch_fitted(&store, &plan);
    assert!(!third[0].2.filled);
}

const CONTRACTS: &str = "
CREATE TABLE `aqcontract` (`contractnumber` int, `contractstartdate` date,
  `contractenddate` date, `contractname` varchar(50), `contractdescription` longtext,
  `booksellerid` int);
INSERT INTO `aqcontract` VALUES (5,'2027-01-01','2027-12-31','Periodicos 2027',
  'Desconto de 10%',7),(6,'2026-01-01',NULL,NULL,NULL,7);
";

#[test]
fn contracts_come_once_and_a_deleted_one_comes_anew() {
    // Item 25.6: Koha's number stays at the edge; switching again adds nothing.
    let dump = format!("{PATRONS}\n{ACQUISITIONS}{CONTRACTS}");
    let plan = plan(dump.as_bytes(), date(2026, 12, 14), &TimeZone::UTC).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch_currencies(&store, &plan);
    let first = switch_fitted(&store, &plan);
    assert_eq!(first[0].2.contracts_added, 2);
    let id = first[0].0;
    let contracts = store.contracts(id).unwrap();
    let names: Vec<(&str, String, String)> = contracts
        .iter()
        .map(|c| {
            (
                c.contract.name.as_str(),
                c.contract.start.to_string(),
                c.contract.end.to_string(),
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            (
                "Contract 6",
                "2026-01-01".to_owned(),
                "2026-01-01".to_owned()
            ),
            (
                "Periodicos 2027",
                "2027-01-01".to_owned(),
                "2027-12-31".to_owned()
            ),
        ]
    );
    let again = switch_fitted(&store, &plan);
    assert_eq!(again[0].2.contracts_added, 0);
    assert_eq!(store.contracts(id).unwrap().len(), 2);
    // A contract deleted since the switch comes anew, and only that one.
    store
        .submit(WriteCommand::Vendors(VendorCommand::DeleteContract(
            contracts[0].id,
        )))
        .unwrap()
        .wait()
        .unwrap();
    let third = switch_fitted(&store, &plan);
    assert_eq!(third[0].2.contracts_added, 1);
    assert_eq!(store.contracts(id).unwrap().len(), 2);
}

#[test]
fn verify_koha_finds_the_vendors_and_contracts_and_names_a_changed_phone() {
    // Item 26 and test 25 of vendors.md.
    let dump = format!("{PATRONS}\n{ACQUISITIONS}{CONTRACTS}");
    let plan = plan(dump.as_bytes(), date(2026, 12, 14), &TimeZone::UTC).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch_currencies(&store, &plan);
    let switched = switch_fitted(&store, &plan);
    let found = store.koha_footprint().unwrap();
    let checked = koha_verify::vendors(&plan, &found);
    assert_eq!((checked.in_dump, checked.arrived), (2, 2));
    assert!(checked.unexplained.is_empty(), "{:?}", checked.unexplained);
    let contracts = koha_verify::contracts(&plan, &found);
    assert_eq!((contracts.in_dump, contracts.arrived), (2, 2));
    assert!(
        contracts.unexplained.is_empty(),
        "{:?}",
        contracts.unexplained
    );

    // A phone changed after the switch is a difference without a cause.
    let id = switched[0].0;
    let stored = store.vendor(id).unwrap().unwrap();
    let mut changed = stored.vendor.clone();
    changed.purchasing.phone = "5555-0199".to_owned();
    store
        .submit(WriteCommand::Vendors(VendorCommand::Edit {
            id,
            row_version: stored.row_version,
            vendor: changed,
        }))
        .unwrap()
        .wait()
        .unwrap();
    let found = store.koha_footprint().unwrap();
    let checked = koha_verify::vendors(&plan, &found);
    assert_eq!(
        checked.unexplained,
        [("7".to_owned(), Unexplained::Field("phone"))]
    );
}

#[test]
fn verify_koha_explains_a_vendor_brought_before_task_11_2() {
    let dump = format!("{PATRONS}\n{ACQUISITIONS}");
    let plan = plan(dump.as_bytes(), date(2026, 12, 14), &TimeZone::UTC).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch_currencies(&store, &plan);
    let id = switch_fitted(&store, &plan)[0].0;
    // As a vendor of task 10.4 whose contacts came without the acquisitions fields.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "DELETE FROM vendor_contact_acquisitions WHERE vendor_id = ?1",
            [id.0],
        )
        .unwrap();
    let found = store.koha_footprint().unwrap();
    let checked = koha_verify::vendors(&plan, &found);
    assert!(checked.unexplained.is_empty(), "{:?}", checked.unexplained);
    assert_eq!(
        checked.explained.get(&Cause::ContactsKept),
        Some(&vec!["7".to_owned()])
    );
}

#[test]
fn the_acquisitions_fields_koha_stored_on_the_oracle_switch_as_fitted() {
    // Item 27 and test 26 of vendors.md: vendor 5 has every acquisitions column, three
    // aliases, two payment method codes, contacts with the acquisitions flags and two
    // contracts; vendor 6 a negative discount.
    let plan = plan(
        format!("{PATRONS}\n{ORACLE}").as_bytes(),
        date(2026, 12, 14),
        &TimeZone::UTC,
    )
    .unwrap();
    let names = std::collections::BTreeMap::from([(
        "REAL".to_owned(),
        CurrencyCode::parse("BRL").unwrap(),
    )]);
    let (_, read) = plan.vendors_batch();
    let fitted = &read.purchasing;
    assert_eq!(fitted.aliases_left, 1, "the alias equal to the name");
    assert_eq!(fitted.discounts_left, 1, "vendor 6's negative discount");
    assert_eq!((fitted.gstreg, fitted.external_ids), (1, 1));
    assert_eq!(read.acquisitions_primaries_left, 1, "Hel");
    assert_eq!(
        read.contracts.days_given, 1,
        "the contract without an end day"
    );

    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (batch, _) = plan.currencies_batch(&names);
    store
        .submit(WriteCommand::Currencies(CurrencyCommand::MigrateKoha(
            Box::new(batch),
        )))
        .unwrap()
        .wait()
        .unwrap();
    let switched = switch_fitted(&store, &plan);
    let (id, _, written) = switched[3];
    // `FICT` has no ISO code, so the currency switch left it out.
    assert_eq!(written.currencies_left, 1);
    assert_eq!(written.methods_added, 2);
    assert_eq!(written.contracts_added, 2);
    let vendor = store.vendor(id).unwrap().unwrap().vendor;
    assert_eq!(vendor.name, "Distribuidora Ficticia");
    let fields = &vendor.purchasing;
    assert_eq!(fields.postal_address, "Caixa Postal 9");
    assert_eq!(fields.physical_address, "Rua Dois, 20\nSala 3\nCentro");
    assert_eq!(
        (
            fields.phone.as_str(),
            fields.fax.as_str(),
            fields.website.as_str()
        ),
        ("5555-0200", "5555-0201", "https://example.org/loja")
    );
    assert_eq!(
        (fields.account_number.as_str(), fields.kind.as_str()),
        ("C-778", "Distribuidora")
    );
    assert_eq!(
        fields.list_currency,
        Some(CurrencyCode::parse("BRL").unwrap())
    );
    assert_eq!(fields.invoice_currency, None);
    assert!(fields.list_includes_tax && !fields.invoice_includes_tax);
    assert_eq!(fields.tax_rate.map(TaxRate::ten_thousandths), Some(1_200));
    assert_eq!(
        fields.discount.map(Discount::ten_thousandths),
        Some(125_000)
    );
    assert_eq!(fields.delivery_days, Some(15));
    assert_eq!(fields.payment_methods, ["BACS", "Card"]);
    assert_eq!(fields.other_names, ["Edicoes Serra", "Acao Cultural"]);
    contacts_and_contracts_of_vendor_5(&store, &vendor, id);
    let sebo = store.vendor(switched[4].0).unwrap().unwrap().vendor;
    assert_eq!(
        (sebo.purchasing.kind.as_str(), sebo.purchasing.discount),
        ("Sebo", None)
    );

    // `verify-koha` finds every vendor and contract as item 25 fits them.
    let found = store.koha_footprint().unwrap();
    let vendors = koha_verify::vendors(&plan, &found);
    assert_eq!((vendors.in_dump, vendors.arrived), (6, 5));
    assert!(vendors.unexplained.is_empty(), "{:?}", vendors.unexplained);
    let contracts = koha_verify::contracts(&plan, &found);
    assert_eq!((contracts.in_dump, contracts.arrived), (2, 2));
    assert!(
        contracts.unexplained.is_empty(),
        "{:?}",
        contracts.unexplained
    );
}

/// Vendor 5's contacts with their acquisitions flags and its contracts (item 27).
fn contacts_and_contracts_of_vendor_5(store: &ElzevirStore, vendor: &Vendor, id: VendorId) {
    let flags: Vec<(&str, bool, bool, bool)> = vendor
        .contacts
        .iter()
        .map(|c| {
            (
                c.fax.as_str(),
                c.orders,
                c.acquisitions_claims,
                c.acquisitions_primary,
            )
        })
        .collect();
    assert_eq!(
        flags,
        [("5555-0202", true, true, true), ("", false, false, false)]
    );
    let contracts: Vec<(String, String, String)> = store
        .contracts(id)
        .unwrap()
        .into_iter()
        .map(|c| {
            (
                c.contract.name,
                c.contract.start.to_string(),
                c.contract.end.to_string(),
            )
        })
        .collect();
    assert_eq!(
        contracts,
        [
            (
                "Sem fim".to_owned(),
                "2026-01-01".to_owned(),
                "2026-01-01".to_owned()
            ),
            (
                "Periodicos 2027".to_owned(),
                "2027-01-01".to_owned(),
                "2027-12-31".to_owned()
            ),
        ]
    );
}
