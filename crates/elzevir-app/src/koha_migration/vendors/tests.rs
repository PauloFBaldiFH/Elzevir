// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's vendors read from a dump (vendors.md, item 13), with fictional vendors and
//! contacts.

use std::fmt::Write as _;

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const TABLES: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `aqbooksellers` (`id` int, `name` longtext, `address1` longtext,
  `phone` varchar(30), `notes` longtext, `url` varchar(255), `active` tinyint(4),
  `gstreg` tinyint(4), `discount` float(6,4), `fax` varchar(50));
CREATE TABLE `aqcontacts` (`id` int, `name` varchar(100), `position` varchar(100),
  `phone` varchar(100), `altphone` varchar(100), `fax` varchar(100), `email` varchar(100),
  `notes` longtext, `orderacquisition` tinyint(1), `claimacquisition` tinyint(1),
  `claimissues` tinyint(1), `acqprimary` tinyint(1), `serialsprimary` tinyint(1),
  `booksellerid` int);
";

const ROWS: &str = "
INSERT INTO `aqbooksellers` VALUES
  (2,'Agência Fictícia',NULL,NULL,'Assinaturas anuais',NULL,1,0,0.0000,NULL),
  (1,'Livraria Imaginária','Rua Um','5555-0000',NULL,'https://example.org',NULL,1,0.1000,NULL),
  (3,'',NULL,NULL,NULL,NULL,0,0,0.0000,NULL),
  (4,'Editora Inventada',NULL,NULL,NULL,NULL,0,NULL,NULL,NULL);
INSERT INTO `aqcontacts` VALUES
  (12,'Bia','Vendas','5555-0002',NULL,NULL,'bia@example.org',NULL,0,0,1,0,1,2),
  (11,'Ana','Periódicos','5555-0001','5555-0009','5555-0008','ana@example.org','Manhãs',
   1,0,1,0,0,2),
  (13,'Caio',NULL,NULL,NULL,NULL,'caio@example.org, dora@example.org',NULL,0,0,1,0,1,2),
  (14,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,0,0,0,0,2),
  (15,'Sem fornecedor',NULL,NULL,NULL,NULL,NULL,NULL,0,0,0,0,0,9),
  (16,'Edu',NULL,NULL,NULL,NULL,NULL,NULL,0,0,1,0,0,4);
";

fn read(dump: &str) -> (KohaVendorsBatch, VendorsRead) {
    plan(
        dump.as_bytes(),
        date(2026, 12, 11),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .vendors_batch()
}

fn dump() -> String {
    format!("{TABLES}{ROWS}")
}

#[test]
fn vendors_come_with_their_contacts_in_koha_order() {
    let (batch, read) = read(&dump());
    let numbers: Vec<u64> = batch.vendors.iter().map(|kept| kept.koha_id).collect();
    assert_eq!(numbers, [1, 2, 4]);
    let agency = &batch.vendors[1].vendor;
    assert_eq!(agency.name, "Agência Fictícia");
    assert!(agency.active);
    assert_eq!(agency.notes, "Assinaturas anuais");
    let names: Vec<&str> = agency.contacts.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Ana", "Bia", "Caio"]);
    let ana = &agency.contacts[0];
    assert_eq!(
        (
            ana.position.as_str(),
            ana.phone.as_str(),
            ana.other_phone.as_str()
        ),
        ("Periódicos", "5555-0001", "5555-0009")
    );
    assert_eq!(
        (ana.email.as_str(), ana.notes.as_str()),
        ("ana@example.org", "Manhãs")
    );
    assert!(ana.serial_claims && !ana.serials_primary);
    assert!(agency.contacts[1].serials_primary);
    // `NULL` and 0 are inactive, as Koha's vendor list shows them.
    assert!(!batch.vendors[0].vendor.active);
    assert!(!batch.vendors[2].vendor.active);
    // Every vendor the batch carries passes the registry's own rules unchanged.
    for kept in &batch.vendors {
        assert_eq!(kept.vendor.clone().checked().unwrap(), kept.vendor);
    }
    assert_eq!(read.nameless, [3]);
    assert_eq!(read.contacts_orphan, 1);
    assert_eq!(read.contacts_empty, 1);
}

#[test]
fn what_the_registry_refuses_is_fitted_and_counted() {
    let (batch, read) = read(&dump());
    let caio = &batch.vendors[1].vendor.contacts[2];
    // Two addresses in one field are left off, and with them the claims flag; the second
    // primary for serials loses its flag.
    assert!(caio.email.is_empty());
    assert!(!caio.serial_claims && !caio.serials_primary);
    assert_eq!(read.emails_left, BTreeMap::from([(2, 1)]));
    assert_eq!(read.primaries_left, 1);
    // Caio's claims flag, and Edu's, who has no address.
    assert_eq!(read.claims_left, 2);
    assert_eq!(batch.vendors[2].vendor.contacts[0].name, "Edu");
    assert!(!batch.vendors[2].vendor.contacts[0].serial_claims);
    // Vendor 1 has an address, a phone, a website, a tax flag and a discount; vendor 2's
    // zeros count as nothing. Ana has a fax and an order flag.
    assert_eq!((read.vendors_later, read.contacts_later), (1, 1));
}

#[test]
fn long_texts_are_cut_and_contacts_past_fifty_left_out() {
    let long_name = "N".repeat(MAX_NAME + 5);
    let long_notes = "x".repeat(MAX_NOTES + 1);
    let long_text = "p".repeat(MAX_CONTACT_TEXT + 1);
    let mut rows = format!(
        "INSERT INTO `aqbooksellers` VALUES (5,'{long_name}',NULL,NULL,'{long_notes}',NULL,1,NULL,NULL,NULL);
INSERT INTO `aqcontacts` VALUES (100,'{long_text}',NULL,NULL,NULL,NULL,NULL,'{long_notes}',0,0,0,0,0,5)"
    );
    for id in 101..=151 {
        write!(
            rows,
            ",({id},'C{id}',NULL,NULL,NULL,NULL,NULL,NULL,0,0,0,0,0,5)"
        )
        .unwrap();
    }
    rows.push(';');
    let (batch, read) = read(&format!("{TABLES}{rows}"));
    let vendor = &batch.vendors[0].vendor;
    assert_eq!(vendor.name.chars().count(), MAX_NAME);
    assert_eq!(vendor.notes.chars().count(), MAX_NOTES);
    assert_eq!(vendor.contacts.len(), MAX_CONTACTS);
    assert_eq!(vendor.contacts[0].name.chars().count(), MAX_CONTACT_TEXT);
    assert_eq!(vendor.contacts[49].name, "C149");
    assert_eq!(read.names_cut, 1);
    assert_eq!(read.notes_cut, 2);
    assert_eq!(read.texts_cut, 1);
    assert_eq!(read.contacts_over, 2);
    assert_eq!(vendor.clone().checked().unwrap(), *vendor);
}

#[test]
fn a_dump_without_vendors_brings_none() {
    let (batch, read) = read(TABLES);
    assert!(batch.vendors.is_empty());
    assert_eq!(read, VendorsRead::default());
}
