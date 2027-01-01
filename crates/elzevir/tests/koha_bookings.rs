// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's bookings through the whole switch (docs/specs/migration/koha-circulation.md, items 30
//! to 34), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

/// The bookings of 2126 are open on whatever day the test runs.
const HEAD: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('EnableBooking','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10), `privacy` int);
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana','FICTRA','ADU',0),
  (2,'X2','Fictício','Beto','FICTRA','ADU',2);
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text, `bookable` int);
INSERT INTO `itemtypes` VALUES ('FICTSIM','Projetor',1),('FICTNAO','Livro',0);
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'BOOKING_CANCELLATION','MUDOU','Mudou de ideia');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `homebranch` varchar(10), `holdingbranch` varchar(10),
  `bookable` tinyint(1));
INSERT INTO `items` VALUES (1,1,'F1','FICTSIM','FICTRA','FICTRA',NULL),
  (2,1,'F2','FICTSIM','FICTRA','FICTRA',0),(3,2,'F3','FICTNAO','FICTRA','FICTRA',1);
CREATE TABLE `bookings` (`booking_id` int, `patron_id` int, `biblio_id` int, `item_id` int,
  `pickup_library_id` varchar(10), `start_date` datetime, `end_date` datetime,
  `creation_date` timestamp, `modification_date` timestamp, `status` varchar(20),
  `cancellation_reason` varchar(80));
INSERT INTO `bookings` VALUES
  (1,1,1,1,'FICTRA','2126-12-20 00:00:00','2126-12-22 23:59:59','2026-12-01 12:00:00','2026-12-01 12:00:00','new',NULL),
  (2,1,1,1,'FICTRA','2026-11-10 00:00:00','2026-11-11 23:59:59','2026-11-01 12:00:00','2026-11-10 13:00:00','completed',NULL),
  (3,2,2,3,'FICTRA','2026-11-10 00:00:00','2026-11-11 23:59:59','2026-11-01 12:00:00','2026-11-02 12:00:00','cancelled','MUDOU'),
  (4,1,2,3,'FICTRA','2026-11-12 00:00:00','2026-11-13 23:59:59','2026-11-01 12:00:00','2026-11-01 12:00:00','new',NULL),
  (5,99,1,1,'FICTRA','2126-12-24 00:00:00','2126-12-24 23:59:59','2026-12-01 12:00:00','2026-12-01 12:00:00','new',NULL);
";

fn dump() -> String {
    let record = |number| {
        format!(
            "INSERT INTO `biblio_metadata` VALUES ({number},{number},'marcxml','MARC21','<record \
                 xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader>\
                 <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Livro {number}\
                 </subfield></datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield \
                 code=\"c\">{number}</subfield><subfield code=\"d\">{number}</subfield></datafield>\
                 </record>');\n"
        )
    };
    let records = record(1) + &record(2);
    format!("{HEAD}{records}")
}

fn elzevir(command: &[&str], data: &Path, sql: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(command)
        .arg("--data-dir")
        .args([data, sql])
        .env_remove("ELZEVIR_SERIAL")
        .env("TZ", "UTC")
        .output()
        .unwrap()
}

fn switch(dump: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    std::fs::write(&sql, dump).unwrap();
    let output = elzevir(&["switch-from-koha", "--rehearsal"], &data, &sql);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    let report = String::from_utf8_lossy(&output.stdout).into_owned();
    (dir, report)
}

fn rows(data: &Path, sql: &str) -> Vec<String> {
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = database.prepare(sql).unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

const OPEN: &str = "\
SELECT p.cardnumber || ' ' || x.barcode || ' ' || (b.asked_item_id = b.item_id) || ' '
       || substr(b.starts, 1, 10) || ' ' || substr(b.ends, 1, 10)
FROM bookings b JOIN patrons p ON p.id = b.patron_id JOIN items x ON x.id = b.item_id";

const ENDED: &str = "\
SELECT outcome || ' ' || coalesce(reason, '-') || ' ' || substr(ended_at, 1, 19) || ' '
       || (patron_id IS NOT NULL)
FROM ended_bookings ORDER BY id";

#[test]
fn the_bookings_come_with_what_may_be_booked() {
    let (dir, report) = switch(&dump());
    let data = dir.path().join("data");
    assert_eq!(rows(&data, OPEN), ["X1 F1 1 2126-12-20 2126-12-22"]);
    assert_eq!(
        rows(&data, ENDED),
        [
            "collected - 2026-11-10T13:00:00 1",
            // Keeps no reading history.
            "cancelled Mudou de ideia 2026-11-02T12:00:00 0",
            "not_collected - 2026-11-13T23:59:59 1",
        ]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT x.barcode || ' ' || b.bookable FROM booking_items b \
             JOIN items x ON x.id = b.item_id ORDER BY x.barcode"
        ),
        ["F2 0", "F3 1"]
    );
    let policies = "SELECT count(*) || '' FROM booking_policies";
    assert_eq!(rows(&data, policies), ["1"]);
    let told = "SELECT kind FROM notices WHERE kind LIKE 'BOOKING%'";
    assert!(rows(&data, told).is_empty());
    for line in [
        "bookings: 1 brought open, 3 that ended, 0 already brought, 1 left out",
        "  booking_id 5: patron not migrated",
        "circulation policies and Items said to be for booking, or not: 3",
        "the module of the bookings is on",
    ] {
        assert!(report.lines().any(|said| said == line), "{line}\n{report}");
    }

    let checked = elzevir(&["verify-koha"], &data, &dir.path().join("koha.sql"));
    let said = String::from_utf8_lossy(&checked.stdout);
    let line = said.lines().find(|line| line.contains("bookings")).unwrap();
    assert!(line.contains('2') && line.contains('1'), "{line}\n{said}");
    assert!(
        checked.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&checked.stderr)
    );
}

#[test]
fn a_koha_with_the_bookings_off_brings_only_those_that_ended() {
    let (dir, report) = switch(&dump().replace("'EnableBooking','1'", "'EnableBooking','0'"));
    let data = dir.path().join("data");
    assert!(rows(&data, OPEN).is_empty());
    assert_eq!(rows(&data, ENDED).len(), 3);
    assert!(report.contains(
        "the module of the bookings is off: Koha had nothing to book, or had them turned off"
    ));
    assert!(report.contains("bookings open in a Koha that had them turned off, left there: 2"));
}
