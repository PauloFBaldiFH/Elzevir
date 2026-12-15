// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's vendors read from a dump (vendors.md, item 13), with fictional vendors and
//! contacts.

use std::fmt::Write as _;

use jiff::civil::date;
use jiff::tz::TimeZone;

use elzevir_domain::acquisitions::rate::{Discount, TaxRate};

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
    // Vendor 1's address, phone, website and discount come; its `gstreg` is counted.
    let livraria = &batch.vendors[0].vendor.purchasing;
    assert_eq!(
        (
            livraria.physical_address.as_str(),
            livraria.phone.as_str(),
            livraria.website.as_str()
        ),
        ("Rua Um", "5555-0000", "https://example.org")
    );
    assert_eq!(
        livraria.discount.map(Discount::ten_thousandths),
        Some(1_000)
    );
    assert_eq!(read.purchasing.gstreg, 1);
    // Ana keeps her fax and her orders flag.
    let ana = &batch.vendors[1].vendor.contacts[0];
    assert_eq!(ana.fax, "5555-0008");
    assert!(ana.orders && !ana.acquisitions_claims);
}

const ACQUISITIONS: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `aqbooksellers` (`id` int, `name` longtext, `address1` longtext,
  `address2` longtext, `address3` longtext, `address4` longtext, `phone` varchar(30),
  `accountnumber` longtext, `type` varchar(255), `notes` longtext, `postal` longtext,
  `url` varchar(255), `active` tinyint(4), `listprice` varchar(10),
  `invoiceprice` varchar(10), `gstreg` tinyint(4), `listincgst` tinyint(4),
  `invoiceincgst` tinyint(4), `tax_rate` decimal(6,4), `discount` float(6,4),
  `fax` varchar(50), `deliverytime` int(11), `external_id` varchar(255),
  `payment_method` varchar(255));
CREATE TABLE `aqcontacts` (`id` int, `name` varchar(100), `fax` varchar(100),
  `email` varchar(100), `orderacquisition` tinyint(1), `claimacquisition` tinyint(1),
  `acqprimary` tinyint(1), `booksellerid` int);
CREATE TABLE `aqbookseller_aliases` (`vendor_alias_id` int, `vendor_id` int,
  `alias` varchar(255));
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'VENDOR_PAYMENT_METHOD','bacs','BACS'),
  (2,'VENDOR_PAYMENT_METHOD','card','Card'),(3,'VENDOR_TYPE','dist','Distribuidora'),
  (4,'LOC','bacs','Estante');
INSERT INTO `aqbooksellers` VALUES
  (7,'Distribuidora Fictícia','Rua Dois, 20','','Sala 3',NULL,'5555-0100','C-778',
   'dist','Notas','Caixa Postal 9','https://example.org/loja',1,'Real','Dólar',1,1,0,
   0.1200,12.5000,'5555-0101',15,'X-1','bacs|card|pix|bacs'),
  (8,'Livraria Inventada',NULL,NULL,NULL,NULL,NULL,NULL,'Sebo',NULL,NULL,NULL,1,NULL,
   NULL,0,NULL,NULL,1.5000,-2.0000,NULL,1200,NULL,NULL);
INSERT INTO `aqcontacts` VALUES (30,'Ana','5555-0102','ana@example.org',1,1,1,7),
  (31,'Bia',NULL,'bia@example.org',0,1,1,7),(32,'Caio',NULL,NULL,1,1,0,7);
INSERT INTO `aqbookseller_aliases` VALUES (3,7,'Edições Serra'),(1,7,'DISTRIBUIDORA ficticia'),
  (2,7,'Ação Cultural'),(4,7,'acao cultural'),(5,7,' '),(6,99,'Sem fornecedor');
";

#[test]
fn the_acquisitions_columns_aliases_and_methods_come_fitted() {
    // Item 25 and test 24 of vendors.md, with fictional vendors.
    let (batch, read) = read(ACQUISITIONS);
    let kept = &batch.vendors[0];
    let fields = &kept.vendor.purchasing;
    assert_eq!(fields.postal_address, "Caixa Postal 9");
    assert_eq!(fields.physical_address, "Rua Dois, 20\nSala 3");
    assert_eq!(
        (fields.phone.as_str(), fields.fax.as_str()),
        ("5555-0100", "5555-0101")
    );
    assert_eq!(
        (fields.account_number.as_str(), fields.kind.as_str()),
        ("C-778", "Distribuidora")
    );
    assert_eq!(
        (
            kept.list_currency.as_deref(),
            kept.invoice_currency.as_deref()
        ),
        (Some("Real"), Some("Dólar"))
    );
    assert!(fields.list_includes_tax && !fields.invoice_includes_tax);
    assert_eq!(fields.tax_rate.map(TaxRate::ten_thousandths), Some(1_200));
    assert_eq!(
        fields.discount.map(Discount::ten_thousandths),
        Some(125_000)
    );
    assert_eq!(fields.delivery_days, Some(15));
    // Codes become their descriptions; one without a value comes as written.
    assert_eq!(fields.payment_methods, ["BACS", "Card", "pix"]);
    assert_eq!(read.purchasing.methods_unknown, 1);
    // Aliases in Koha's order, without the one equal to the name, the repeated one and
    // the empty one.
    assert_eq!(fields.other_names, ["Ação Cultural", "Edições Serra"]);
    assert_eq!(read.purchasing.aliases_left, 3);
    assert_eq!(read.purchasing.aliases_orphan, 1);
    // Contacts: Ana keeps every flag; Bia loses the second primary; Caio, without an
    // address, loses the orders and claims flags.
    let flags: Vec<(bool, bool, bool)> = kept
        .vendor
        .contacts
        .iter()
        .map(|c| (c.orders, c.acquisitions_claims, c.acquisitions_primary))
        .collect();
    assert_eq!(
        flags,
        [
            (true, true, true),
            (false, true, false),
            (false, false, false)
        ]
    );
    assert_eq!(kept.vendor.contacts[0].fax, "5555-0102");
    assert_eq!(read.acquisitions_primaries_left, 1);
    assert_eq!(read.acquisitions_flags_left, 2);
    // A type without a value comes as written; a tax rate over 99.99%, a negative
    // discount and a delivery time over 999 days come as none.
    let other = &batch.vendors[1].vendor.purchasing;
    assert_eq!(other.kind, "Sebo");
    assert_eq!(
        (other.tax_rate, other.discount, other.delivery_days),
        (None, None, None)
    );
    assert_eq!(
        (
            read.purchasing.tax_rates_left,
            read.purchasing.discounts_left,
            read.purchasing.delivery_left
        ),
        (1, 1, 1)
    );
    assert_eq!(
        (read.purchasing.gstreg, read.purchasing.external_ids),
        (1, 1)
    );
    for kept in &batch.vendors {
        let name = kept.vendor.name.clone();
        let fields = kept.vendor.purchasing.clone();
        assert_eq!(fields.clone().checked(&name).unwrap(), fields);
        assert_eq!(kept.vendor.clone().checked().unwrap(), kept.vendor);
    }
}

const CONTRACTS: &str = "
CREATE TABLE `aqcontract` (`contractnumber` int, `contractstartdate` date,
  `contractenddate` date, `contractname` varchar(50), `contractdescription` longtext,
  `booksellerid` int);
INSERT INTO `aqcontract` VALUES (5,'2027-01-01','2027-12-31','Periodicos 2027',
  'Desconto de 10%',7),(3,'2026-01-01',NULL,NULL,NULL,7),
  (4,'2026-06-01','2026-05-01','Invertido',NULL,7),(6,NULL,NULL,'Sem dias',NULL,7),
  (9,'2026-01-01','2026-12-31','Sem fornecedor',NULL,99);
";

#[test]
fn contracts_come_with_their_vendor_fitted() {
    // Item 25.6 of vendors.md.
    let (batch, read) = read(&format!("{ACQUISITIONS}{CONTRACTS}"));
    let contracts: Vec<(u64, &str, String, String)> = batch.vendors[0]
        .contracts
        .iter()
        .map(|kept| {
            let draft = &kept.contract;
            (
                kept.koha_id,
                draft.name.as_str(),
                draft.start.unwrap().to_string(),
                draft.end.unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        contracts,
        [
            (
                3,
                "Contract 3",
                "2026-01-01".to_owned(),
                "2026-01-01".to_owned()
            ),
            (
                4,
                "Invertido",
                "2026-06-01".to_owned(),
                "2026-06-01".to_owned()
            ),
            (
                5,
                "Periodicos 2027",
                "2027-01-01".to_owned(),
                "2027-12-31".to_owned()
            ),
        ]
    );
    assert_eq!(
        batch.vendors[0].contracts[2].contract.description,
        "Desconto de 10%"
    );
    let fitted = &read.contracts;
    assert_eq!(
        (
            fitted.names_given,
            fitted.days_given,
            fitted.ends_moved,
            fitted.orphan
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(fitted.without_days, [6]);
    for kept in &batch.vendors[0].contracts {
        kept.contract.clone().checked().unwrap();
    }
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
