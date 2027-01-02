// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's EDIFACT accounts through the whole switch
//! (docs/specs/acquisitions/edifact.md, items 100 to 107), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::Command;

const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('EDIFACT','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central'),('FICTRB','Bairro');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Dora','FICTRA','ADU'),
  (2,'X2','Fictício','Elias','FICTRA','ADU'),(3,'X3','Fictícia','Gil','FICTRA','ADU');
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTLONG','Longo');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
INSERT INTO `biblio_metadata` VALUES (1,1,'marcxml','MARC21','<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader><datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Livro Fictício</subfield></datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">1</subfield><subfield code=\"d\">1</subfield></datafield></record>');
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `homebranch` varchar(10), `holdingbranch` varchar(10));
INSERT INTO `items` VALUES (1,1,'NOSSO','FICTLONG','FICTRA','FICTRA');
CREATE TABLE `aqbooksellers` (`id` int(11) NOT NULL, `name` longtext NOT NULL,
  `active` tinyint(4) DEFAULT NULL);
INSERT INTO `aqbooksellers` VALUES (1,'Livraria Fictícia',1),(2,'Distribuidora Fictícia',1);
CREATE TABLE `file_transports` (`file_transport_id` int, `name` varchar(80), `host` varchar(80),
  `port` int, `transport` varchar(10), `passive` tinyint(1), `user_name` varchar(80),
  `password` mediumtext, `key_file` mediumtext, `auth_mode` varchar(10),
  `download_directory` mediumtext, `upload_directory` mediumtext);
INSERT INTO `file_transports` VALUES
  (1,'Um','edi.example.org',22,'sftp',1,'biblioteca','CIFRADO',NULL,'password','/saida/','/entrada/'),
  (2,'Dois','localhost',22,'local',1,NULL,NULL,NULL,'noauth','/tmp/saida/',NULL);
CREATE TABLE `vendor_edi_accounts` (`id` int, `description` mediumtext, `last_activity` date,
  `vendor_id` int, `san` varchar(20), `standard` varchar(3), `id_code_qualifier` varchar(3),
  `quotes_enabled` tinyint(1), `invoices_enabled` tinyint(1), `orders_enabled` tinyint(1),
  `responses_enabled` tinyint(1), `auto_orders` tinyint(1), `shipment_budget` int,
  `plugin` varchar(256), `file_transport_id` int, `po_is_basketname` tinyint(1));
INSERT INTO `vendor_edi_accounts` VALUES
  (1,'Pedidos',NULL,1,'5012340000001','BIC','14',1,1,1,1,1,77,'',1,1),
  (2,'',NULL,2,'FICT2','EUR','91',1,0,0,0,0,NULL,'',2,0),
  (3,'De ninguém',NULL,99,'FICT3','EUR','91',1,0,0,0,0,NULL,'',NULL,0),
  (4,'Repetida',NULL,2,'fict2','EUR','91',1,0,0,0,0,NULL,'',NULL,0);
CREATE TABLE `edifact_ean` (`ee_id` int, `description` varchar(128), `branchcode` varchar(10),
  `ean` varchar(15), `id_code_qualifier` varchar(3));
INSERT INTO `edifact_ean` VALUES (1,'Todas',NULL,'7890000000001','14'),
  (2,'','FICTRB','7890000000002','14'),(3,'','FICTRB','7890000000003','14'),
  (4,'','SUMIU','7890000000004','14');
";

/// Switches `dump` in `dir`, and gives the report.
fn switched(dump: &str, dir: &Path) -> String {
    let sql = dir.join("koha.sql");
    std::fs::write(&sql, dump).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["switch-from-koha", "--rehearsal", "--data-dir"])
        .args([dir.join("data"), sql])
        .env_remove("ELZEVIR_SERIAL")
        .env("TZ", "UTC")
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn rows(dir: &Path, sql: &str) -> Vec<String> {
    let database = rusqlite::Connection::open(dir.join("data/elzevir.db")).unwrap();
    let mut statement = database.prepare(sql).unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn the_accounts_come_as_connections_that_wait_for_their_passwords() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(DUMP, dir);
    assert_eq!(
        rows(
            dir,
            "SELECT c.description || '|' || v.name || '|' || c.code || '|' || c.given_by || '|' ||
                    c.orders || '|' || c.order_number || '|' || c.copy_sequence || '|' ||
                    c.marks_answers || '|' || c.quotes || c.responses || c.invoices || '|' ||
                    c.applies_quotes || c.applies_responses || c.applies_invoices ||
                    c.orders_quotes || '|' || coalesce(s.host || ' ' || s.takes_from, '-')
             FROM edi_connections c JOIN vendors v ON v.id = c.vendor_id
             LEFT JOIN edi_servers s ON s.connection_id = c.id ORDER BY c.id"
        ),
        [
            "Pedidos|Livraria Fictícia|5012340000001|14|real|name|sublocation|1|111|0000|\
             edi.example.org /saida/",
            "Distribuidora Fictícia|Distribuidora Fictícia|FICT2|91|no|basket|sublocation|0|100|\
             0000|-",
        ]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT o.code || '|' || coalesce(b.name, 'all') FROM edi_own_codes o
             LEFT JOIN branches b ON b.id = o.branch_id ORDER BY 1"
        ),
        ["7890000000001|all", "7890000000002|Bairro"]
    );
    for line in [
        "EDIFACT: 2 connections with vendors brought, 0 already here; 1 servers; 2 codes of the \
         library, 0 already here",
        "1 accounts left out: an account before it has the same code",
        "1 accounts left out: their vendor did not come",
        "1 connections came without the fund of the delivery",
        "2 codes of the library left out",
        "1 connections came by hand",
        "1 accounts ordered the baskets of quotes by themselves",
        "passwords and keys do not come",
        "the module of EDIFACT is on",
        "read by the switch: the EDIFACT accounts of vendors",
    ] {
        assert!(report.contains(line), "{line} not in {report}");
    }
    assert!(!report.contains("CIFRADO"), "{report}");
}

#[test]
fn a_library_that_did_not_use_it_has_the_module_off() {
    let dir = tempfile::tempdir().unwrap();
    let dump = DUMP.replace("'EDIFACT','1'", "'EDIFACT','0'");
    let report = switched(&dump, dir.path());
    assert!(report.contains("the module of EDIFACT is off"), "{report}");
}

/// The accounts of MARC files of orders (order-files.md, items 13 to 15).
const MARC_ACCOUNTS: &str = "\
CREATE TABLE `marc_order_accounts` (`id` int, `description` varchar(250), `vendor_id` int,
  `budget_id` int, `download_directory` mediumtext, `matcher_id` int,
  `match_field` varchar(10), `match_value` varchar(50), `basket_name_field` varchar(10));
INSERT INTO `marc_order_accounts` VALUES
  (1,'Romances',1,88,'/srv/ficticio/um',NULL,'245$a','Romance','947$f'),
  (2,'Todos',3,NULL,'/srv/ficticio/tres',4,'','',''),
  (3,'Outros',3,NULL,'/srv/ficticio/tres',NULL,'245$a','Outro',''),
  (4,'De ninguém',99,NULL,'/srv/ficticio/x',NULL,'','','');
INSERT INTO `aqbooksellers` VALUES (3,'Editora Fictícia',1);
";

#[test]
fn the_accounts_of_marc_files_come_as_rules_of_the_connection_of_their_vendor() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let dump = DUMP.replace("'EDIFACT','1'", "'EDIFACT','0'") + MARC_ACCOUNTS;
    let report = switched(&dump, dir);
    assert_eq!(
        rows(
            dir,
            "SELECT r.description || '|' || v.name || '|' || c.code || '|' || c.given_by || '|' ||
                    c.is_on || c.quotes || c.responses || c.invoices || c.applies_quotes || '|' ||
                    coalesce(nullif(r.match_field || ' ' || r.match_value, ' '), '-') || '|' ||
                    coalesce(nullif(r.name_field, ''), '-') || '|' || coalesce(r.finds_by, '-')
             FROM edi_order_rules r JOIN edi_connections c ON c.id = r.connection_id
             JOIN vendors v ON v.id = c.vendor_id ORDER BY r.id"
        ),
        [
            "Romances|Livraria Fictícia|5012340000001|14|11110|245$a Romance|947$f|-",
            "Todos|Editora Fictícia|KOHA-MARC-2|92|11000|-|-|isbn",
            "Outros|Editora Fictícia|KOHA-MARC-2|92|11000|245$a Outro|-|-",
        ]
    );
    for line in [
        "rules for MARC files of orders: 3 brought, 0 already here; 1 connections made for them",
        "1 accounts left out: their vendor did not come",
        "1 rules came without their fund",
        "Romances: its files were in /srv/ficticio/um, in the server of Koha",
        "the module of EDIFACT is on",
    ] {
        assert!(report.contains(line), "{line} not in {report}");
    }
}

/// A quote of the first vendor, in the interchange `number`, as a dump writes it.
fn quote(number: &str) -> String {
    format!(
        "UNA:+.? \\'UNB+UNOC:3+5012340000001:14+7890000000001:14+270101:1200+{number}\\'\
         UNH+1+QUOTES:D:96A:UN:EAN002\\'BGM+31C::28+{number}+9\\'\
         LIN+1++9780000000026:EN\\'IMD+L+050+:::A casa nova\\'QTY+1:1\\'PRI+AAE:10\\'\
         UNS+S\\'CNT+2:1\\'UNT+9+1\\'UNZ+1+{number}\\'"
    )
}

#[test]
fn the_messages_come_and_what_koha_applied_is_not_applied_again() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let (first, second) = (quote("Q1"), quote("Q2"));
    let messages = format!(
        "CREATE TABLE `edifact_messages` (`id` int, `message_type` varchar(10),
           `transfer_date` date, `edi_acct` int, `status` mediumtext, `basketno` int,
           `raw_msg` longtext, `filename` mediumtext, `deleted` tinyint(1));
         INSERT INTO `edifact_messages` VALUES
           (1,'QUOTE','2026-12-01',1,'received',NULL,'{first}','a.CEQ',0),
           (2,'QUOTE','2026-12-02',1,'new',NULL,'{second}','b.CEQ',0),
           (3,'QUOTE','2026-12-03',1,'new',NULL,'nada','c.CEQ',0),
           (4,'ORDERS','2026-12-03',1,'sent',NULL,'UNA','f.CEP',0);\n"
    );
    let report = switched(&format!("{DUMP}{messages}"), dir);
    assert_eq!(
        rows(
            dir,
            "SELECT m.number || '|' || m.standing || '|' || c.description
             FROM edi_messages m JOIN edi_connections c ON c.id = m.connection_id ORDER BY m.id"
        ),
        ["Q1|done|Pedidos", "Q2|waiting|Pedidos"]
    );
    for line in [
        "messages of vendors: 2 brought, 1 of them wait for somebody; 0 already here, 0 left out",
        "1 files do not read as EDIFACT, and stay in Koha",
        "1 orders sent stay in Koha",
    ] {
        assert!(report.contains(line), "{line} not in {report}");
    }
    assert!(rows(dir, "SELECT name FROM baskets").is_empty());
}
