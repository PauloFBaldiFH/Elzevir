// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's groups of Items through the whole switch (docs/specs/circulation/volume-holds.md,
//! items 16 to 18), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::Command;

/// Five Items of a title: two in "Volume 1", of which one says so already, one in "Volume 2",
/// one in a group with no name and one in none.
const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('EnableItemGroups','1'),('EnableItemGroupHolds','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTA','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana','FICTA','ADU'),
  (2,'X2','Fictício','Beto','FICTA','ADU'),(3,'X3','Fictícia','Caio','FICTA','ADU');
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTLONG','Longo');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
INSERT INTO `biblio_metadata` VALUES (1,1,'marcxml','MARC21','<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader><datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Obra Fictícia</subfield></datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">1</subfield><subfield code=\"d\">1</subfield></datafield></record>');
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `homebranch` varchar(10), `holdingbranch` varchar(10),
  `enumchron` mediumtext);
INSERT INTO `items` VALUES (1,1,'F1','FICTLONG','FICTA','FICTA','v.1 ex.1'),
  (2,1,'F2','FICTLONG','FICTA','FICTA','volume 1'),(3,1,'F3','FICTLONG','FICTA','FICTA',NULL),
  (4,1,'F4','FICTLONG','FICTA','FICTA','v.3'),(5,1,'F5','FICTLONG','FICTA','FICTA',NULL);
CREATE TABLE `item_groups` (`item_group_id` int, `biblio_id` int, `display_order` int,
  `description` mediumtext);
INSERT INTO `item_groups` VALUES (1,1,0,' Volume  1 '),(2,1,1,'Volume 2'),(3,1,2,''),
  (4,1,3,'Volume 9');
CREATE TABLE `item_group_items` (`item_group_items_id` int, `item_group_id` int, `item_id` int);
INSERT INTO `item_group_items` VALUES (1,1,1),(2,1,2),(3,2,3),(4,3,4),(5,2,99);
CREATE TABLE `reserves` (`reserve_id` int, `borrowernumber` int, `biblionumber` int,
  `reservedate` date, `branchcode` varchar(10), `priority` int, `found` varchar(1),
  `itemnumber` int, `timestamp` timestamp, `item_group_id` int);
INSERT INTO `reserves` VALUES
  (1,1,1,'2026-12-01','FICTA',1,NULL,NULL,'2026-12-01 13:00:00',2),
  (2,2,1,'2026-12-02','FICTA',2,NULL,NULL,'2026-12-02 13:00:00',NULL),
  (3,3,1,'2026-12-03','FICTA',3,NULL,NULL,'2026-12-03 13:00:00',4);
";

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

const VOLUMES: &str = "\
SELECT i.barcode || ': ' || v.volume || ' (' || coalesce(u.statement, '-') || ')'
FROM item_volumes v JOIN items i ON i.id = v.item_id JOIN item_issues u ON u.item_id = i.id
ORDER BY i.barcode";

const HOLDS: &str = "SELECT coalesce(volume, '-') FROM holds ORDER BY priority";

#[test]
fn a_group_is_the_volume_of_its_items_and_of_its_holds() {
    let dir = tempfile::tempdir().unwrap();
    let report = switched(DUMP, dir.path());
    assert_eq!(
        rows(dir.path(), VOLUMES),
        [
            "F1: Volume 1 (v.1 ex.1)",
            "F2: volume 1 (volume 1)",
            "F3: Volume 2 (-)",
            "F4: v.3 (v.3)",
        ]
    );
    assert_eq!(rows(dir.path(), HOLDS), ["Volume 2", "-", "-"]);
    for line in [
        "groups of Items: 2 Items say the volume of their group, 1 said it already, 0 keep an \
         enumeration of their own, 1 left out; 1 groups have no name",
        "holds on a volume: 1, and 1 on a group whose name no Item says, which are now on the \
         title",
        "new holds on a volume: turn on circulation.holds.hold_by_volume under Administration, \
         as Koha has them on",
    ] {
        assert!(report.lines().any(|said| said == line), "{line}\n{report}");
    }
}

#[test]
fn with_the_groups_off_in_koha_none_comes() {
    let dir = tempfile::tempdir().unwrap();
    let off = DUMP.replace("'EnableItemGroups','1'", "'EnableItemGroups','0'");
    let report = switched(&off, dir.path());
    assert_eq!(
        rows(dir.path(), VOLUMES),
        [
            "F1: v.1 ex.1 (v.1 ex.1)",
            "F2: volume 1 (volume 1)",
            "F4: v.3 (v.3)"
        ]
    );
    assert_eq!(rows(dir.path(), HOLDS), ["-", "-", "-"]);
    let line = "groups of Items: 4 left out, because EnableItemGroups is off";
    assert!(report.lines().any(|said| said == line), "{report}");
}
