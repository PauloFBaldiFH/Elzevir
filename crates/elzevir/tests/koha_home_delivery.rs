// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's housebound patrons through the whole switch
//! (docs/specs/circulation/home-delivery.md, items 18 to 20), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::Command;

const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('HouseboundModule','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central');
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
CREATE TABLE `housebound_profile` (`borrowernumber` int, `day` mediumtext,
  `frequency` mediumtext, `fav_itemtypes` mediumtext, `fav_subjects` mediumtext,
  `fav_authors` mediumtext, `referral` mediumtext, `notes` mediumtext);
INSERT INTO `housebound_profile` VALUES
  (1,'friday','EW','Letra grande','Jardins',NULL,'Pela vizinha','Portão azul'),
  (2,'any','MENSAL','','',NULL,NULL,''),(77,'any','EW','','',NULL,NULL,'');
CREATE TABLE `housebound_role` (`borrowernumber_id` int, `housebound_chooser` tinyint(1),
  `housebound_deliverer` tinyint(1));
INSERT INTO `housebound_role` VALUES (3,0,1);
CREATE TABLE `housebound_visit` (`id` int, `borrowernumber` int, `appointment_date` date,
  `day_segment` varchar(10), `chooser_brwnumber` int, `deliverer_brwnumber` int);
INSERT INTO `housebound_visit` VALUES (1,1,'2099-01-09','morning',3,3),
  (2,1,'2019-01-09','morning',3,3);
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
fn who_gets_books_at_home_comes_still_to_be_asked_and_without_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(DUMP, dir);
    assert_eq!(
        rows(
            dir,
            "SELECT p.cardnumber || '|' || coalesce(s.weekday, '-') || '|' || s.weeks || '|' ||
                    s.materials || '|' || s.note || '|' || coalesce(s.agreed_on, 'to ask')
             FROM home_delivery_profiles s JOIN patrons p ON p.id = s.patron_id ORDER BY 1"
        ),
        ["X1|5|1|Letra grande|Portão azul|to ask", "X2|-|0|||to ask"]
    );
    // Who only takes the books does not choose them, and the old visit is not kept.
    assert_eq!(
        rows(
            dir,
            "SELECT v.day || '|' || v.part || '|' || h.task || '|' || p.cardnumber
             FROM home_delivery_visits v JOIN home_delivery_visit_helpers h ON h.visit_id = v.id
             JOIN patrons p ON p.id = h.patron_id"
        ),
        ["2099-01-09|morning|deliver|X3"]
    );
    for line in [
        "home delivery: 2 patrons brought, 0 already here, 1 left out",
        "1 helpers; 1 visits, 1 left out",
        "ask each one in 90 days",
        "1 have a frequency with no number of weeks",
        "the module of home delivery is on",
        "read by the switch: home delivery",
    ] {
        assert!(report.contains(line), "{line} not in {report}");
    }
    assert!(!report.contains("vizinha"), "{report}");
}

#[test]
fn a_library_that_did_not_use_it_has_the_module_off() {
    let dir = tempfile::tempdir().unwrap();
    let dump = DUMP.replace("'HouseboundModule','1'", "'HouseboundModule','0'");
    let report = switched(&dump, dir.path());
    assert!(
        report.contains("the module of home delivery is off"),
        "{report}"
    );
}
