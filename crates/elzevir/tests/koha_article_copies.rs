// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's requests for articles through the whole switch
//! (docs/specs/circulation/article-copies.md, section 5), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::Command;

const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('ArticleRequests','1'),
  ('ArticleRequestsMandatoryFields','volume,pages'),
  ('ArticleRequestsSupportedFormats','SCAN|PHOTOCOPY'),
  ('ArticleRequestsLinkControl','always'),('ArticleRequestsOpacHostRedirection','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana','FICTRA','ADU');
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTLONG','Longo');
CREATE TABLE `circulation_rules` (`id` int(11) NOT NULL, `branchcode` varchar(10),
  `categorycode` varchar(10), `itemtype` varchar(10), `rule_name` varchar(32) NOT NULL,
  `rule_value` varchar(32) NOT NULL);
INSERT INTO `circulation_rules` VALUES (1,NULL,NULL,NULL,'article_requests','yes'),
  (2,NULL,NULL,NULL,'open_article_requests_limit',''),
  (3,NULL,NULL,NULL,'article_request_fee','2.50');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
INSERT INTO `biblio_metadata` VALUES (1,1,'marcxml','MARC21','<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader><datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Revista Fictícia</subfield></datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">1</subfield><subfield code=\"d\">1</subfield></datafield></record>');
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `homebranch` varchar(10), `holdingbranch` varchar(10));
INSERT INTO `items` VALUES (1,1,'NOSSO','FICTLONG','FICTRA','FICTRA');
CREATE TABLE `accountlines` (`accountlines_id` int, `borrowernumber` int, `date` timestamp,
  `amount` decimal(28,6), `description` mediumtext, `credit_type_code` varchar(80),
  `debit_type_code` varchar(80), `status` varchar(16), `payment_type` varchar(80),
  `amountoutstanding` decimal(28,6), `timestamp` timestamp, `note` mediumtext,
  `interface` varchar(16), `branchcode` varchar(10), `itemnumber` int);
INSERT INTO `accountlines` VALUES
  (8,1,'2026-10-01 09:00:00',2.5,NULL,NULL,'ARTICLE_REQUEST',NULL,NULL,0,'2026-10-02 09:00:00',NULL,'opac','FICTRA',NULL),
  (9,1,'2026-10-05 12:00:00',2.5,NULL,NULL,'ARTICLE_REQUEST',NULL,NULL,2.5,'2026-10-05 12:00:00',NULL,'opac','FICTRA',NULL);
CREATE TABLE `article_requests` (`id` int, `borrowernumber` int, `biblionumber` int,
  `itemnumber` int, `branchcode` varchar(10), `title` mediumtext, `author` mediumtext,
  `volume` mediumtext, `issue` mediumtext, `date` mediumtext, `pages` mediumtext,
  `chapters` mediumtext, `patron_notes` mediumtext, `status` varchar(20), `notes` mediumtext,
  `format` varchar(20), `urls` mediumtext, `cancellation_reason` varchar(80), `debit_id` int,
  `created_on` timestamp, `updated_on` timestamp, `toc_request` tinyint(4));
INSERT INTO `article_requests` VALUES
  (4,1,1,1,'FICTRA','Um artigo','Autora','3','2','1999','10-20',NULL,'Com pressa','PROCESSING',NULL,'SCAN',NULL,NULL,9,'2026-10-05 12:00:00','2026-10-06 12:00:00',0),
  (5,1,1,NULL,'FICTRA',NULL,NULL,NULL,NULL,NULL,NULL,'2',NULL,'CANCELED','Volume em falta','PHOTOCOPY',NULL,NULL,NULL,'2026-10-01 12:00:00','2026-10-02 12:00:00',0),
  (6,77,1,NULL,'FICTRA','De ninguém',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'PENDING',NULL,'PHOTOCOPY',NULL,NULL,NULL,'2026-10-01 12:00:00','2026-10-02 12:00:00',0);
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
fn the_requests_come_with_their_charge_and_the_library_goes_on_as_it_chose() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(DUMP, dir);
    assert_eq!(
        rows(
            dir,
            "SELECT k.request_id || '|' || r.state || '|' || r.title || '|' || a.title || '|' ||
                    a.format || '|' || coalesce(i.barcode, '-') || '|' || r.patron_note || '|' ||
                    r.reason || '|' || coalesce(r.finished_on, '-') || '|' || r.shelf
             FROM koha_article_copy_keys k JOIN interlibrary_requests r ON r.id = k.local_id
             JOIN article_copies a ON a.request_id = r.id LEFT JOIN items i ON i.id = a.item_id
             ORDER BY k.request_id"
        ),
        [
            "4|promised|Um artigo|Revista Fictícia|file|NOSSO|Com pressa||-|1",
            "5|cancelled|Revista Fictícia|Revista Fictícia|paper|-||Volume em falta|2026-10-02|1",
        ]
    );
    // The charge of the first one is the line of its day, and the other line is of neither.
    assert_eq!(
        rows(
            dir,
            "SELECT k.request_id || '|' || l.outstanding FROM interlibrary_charges c
             JOIN account_lines l ON l.id = c.line_id
             JOIN koha_article_copy_keys k ON k.local_id = c.request_id"
        ),
        ["4|250"]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT copies_wanted || '|' || copies_formats || '|' || copies_link || '|' ||
                    copies_follow_host FROM opac_account_settings"
        ),
        ["volume,pages|paper,file|always|1"]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT value FROM circulation_rules WHERE kind = 'open_article_requests_limit'"
        ),
        [""],
        "an empty limit keeps its text, and allows none (items 5 and 27)"
    );
    for line in [
        "copies of articles: 2 brought, 1 left out",
        "the module of the copies of articles is on",
        "the module of the interlibrary loans is off, as in Koha",
        "read by the switch: the copies of articles",
    ] {
        assert!(report.contains(line), "{line} not in {report}");
    }
}
