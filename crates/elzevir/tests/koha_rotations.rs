// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's stock rotation and its limits of Items by library through the whole switch
//! (docs/specs/circulation/rotation.md, items 25 and 26), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::process::Command;

const HEAD: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('StockRotation','1'),('UseLibraryFloatLimits','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central'),('FICTRB','Bairro');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10), `privacy` int);
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana','FICTRA','ADU',0);
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTLONG','Longo');
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `homebranch` varchar(10), `holdingbranch` varchar(10));
INSERT INTO `items` VALUES (1,1,'F1','FICTLONG','FICTRA','FICTRA'),
  (2,1,'F2','FICTLONG','FICTRA','FICTRA'),(3,1,'F3','FICTLONG','FICTRB','FICTRB');
CREATE TABLE `stockrotationrotas` (`rota_id` int, `title` varchar(100), `description` text,
  `cyclical` tinyint(1), `active` tinyint(1));
INSERT INTO `stockrotationrotas` VALUES (1,'Large print','Twice a year',1,1),
  (2,'Nowhere','',0,1);
CREATE TABLE `stockrotationstages` (`stage_id` int, `position` int, `rota_id` int,
  `branchcode_id` varchar(10), `duration` int);
INSERT INTO `stockrotationstages` VALUES (7,2,1,'FICTRB',30),(8,1,1,'FICTRA',90),
  (9,3,1,'GONE',30),(10,1,2,'GONE',30);
CREATE TABLE `stockrotationitems` (`itemnumber_id` int, `stage_id` int, `indemand` tinyint(1),
  `fresh` tinyint(1));
INSERT INTO `stockrotationitems` VALUES (1,8,1,0),(3,7,0,0),(99,8,0,0);
CREATE TABLE `branchtransfers` (`branchtransfer_id` int, `itemnumber` int,
  `daterequested` timestamp, `datesent` datetime, `frombranch` varchar(10),
  `datearrived` datetime, `datecancelled` datetime, `tobranch` varchar(10), `reason` varchar(40));
INSERT INTO `branchtransfers` VALUES
  (1,3,'2026-10-01 12:00:00','2026-10-01 12:00:00','FICTRA','2026-10-02 12:00:00',NULL,'FICTRB',
   'StockrotationAdvance');
CREATE TABLE `library_float_limits` (`branchcode` varchar(10), `itemtype` varchar(10),
  `float_limit` int);
INSERT INTO `library_float_limits` VALUES ('FICTRA','FICTLONG',40),('FICTRB','FICTLONG',0),
  ('GONE','FICTLONG',5);
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
INSERT INTO `biblio_metadata` VALUES (1,1,'marcxml','MARC21','<record \
xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader>\
<datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Livro</subfield></datafield>\
<datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">1</subfield>\
<subfield code=\"d\">1</subfield></datafield></record>');
";

/// The report of the switch of `dump`, and its data.
fn switch(dump: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    std::fs::write(&sql, dump).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["switch-from-koha", "--rehearsal", "--data-dir"])
        .args([&data, &sql])
        .env_remove("ELZEVIR_SERIAL")
        .env("TZ", "UTC")
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    (dir, String::from_utf8_lossy(&output.stdout).into_owned())
}

fn rows(dir: &tempfile::TempDir, sql: &str) -> Vec<String> {
    let database = rusqlite::Connection::open(dir.path().join("data/elzevir.db")).unwrap();
    let mut statement = database.prepare(sql).unwrap();
    let rows = statement.query_map([], |row| row.get(0)).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

const MODULE: &str =
    "SELECT CAST(is_on AS TEXT) FROM module_settings WHERE module = 'rotation' AND is_on = 1";

#[test]
fn the_switch_brings_the_rotations_their_items_and_the_limits() {
    let (dir, report) = switch(HEAD);
    for line in [
        "rotations: 1 brought, 1 left out; stages left out: 1; items on them: 2, left out: 1",
        "limits of items by branch: 2 set, 1 left out",
        "the module of the rotation is on",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
    assert_eq!(
        rows(
            &dir,
            "SELECT r.name || '|' || r.note || '|' || r.starts_again || r.changes_home || r.is_on
                 || '|' || b.name || ' ' || s.days
             FROM rotations r JOIN rotation_stages s ON s.rotation_id = r.id
             JOIN branches b ON b.id = s.branch_id ORDER BY s.position",
        ),
        [
            "Large print|Twice a year|111|Central 90",
            "Large print|Twice a year|111|Bairro 30"
        ]
    );
    // The first never travelled on it: its days start with the switch.
    let items = rows(
        &dir,
        "SELECT i.barcode || ' ' || b.name || ' ' || m.longer || ' '
             || CASE WHEN i.barcode = 'F1' THEN (m.since IS NOT NULL) ELSE m.since END
         FROM rotation_items m JOIN items i ON i.id = m.item_id
         JOIN rotation_stages s ON s.id = m.stage_id JOIN branches b ON b.id = s.branch_id
         ORDER BY i.barcode",
    );
    assert_eq!(items, ["F1 Central 1 1", "F3 Bairro 0 2026-10-02"]);
    assert_eq!(
        rows(
            &dir,
            "SELECT b.name || ' ' || l.most FROM item_limits l JOIN branches b
             ON b.id = l.branch_id ORDER BY b.name",
        ),
        ["Bairro 0", "Central 40"]
    );
    assert_eq!(
        rows(
            &dir,
            "SELECT CAST(item_limits AS TEXT) FROM circulation_settings"
        ),
        ["1"]
    );
    assert_eq!(rows(&dir, MODULE), ["1"]);
}

#[test]
fn a_library_without_stock_rotation_keeps_the_module_off() {
    let (dir, report) = switch(&HEAD.replace("('StockRotation','1')", "('StockRotation','0')"));
    assert!(
        report.contains("the module of the rotation is off, as in Koha"),
        "{report}"
    );
    assert!(rows(&dir, MODULE).is_empty());
}
