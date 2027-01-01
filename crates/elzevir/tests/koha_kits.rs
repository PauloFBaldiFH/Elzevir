// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items Koha keeps in others through the whole switch
//! (docs/specs/migration/koha-circulation.md, items 35 to 37), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

/// The kit K has four Items in it: one there, one missing, one of a number of its own, and one
/// that never came.
const HEAD: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('BundleNotLoanValue','3'),('BundleLostValue','5');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10), `privacy` int);
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana','FICTRA','ADU',0);
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTKIT','Kit');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `homebranch` varchar(10), `holdingbranch` varchar(10),
  `notforloan` tinyint, `itemlost` tinyint, `itemlost_on` datetime);
INSERT INTO `items` VALUES (1,1,'K','FICTKIT','FICTRA','FICTRA',0,0,NULL),
  (2,1,'F2','FICTKIT','FICTRA','FICTRA',3,0,NULL),
  (3,2,'F3','FICTKIT','FICTRA','FICTRA',3,5,'2026-11-10 12:00:00'),
  (4,2,'F4','FICTKIT','FICTRA','FICTRA',2,1,'2026-11-11 12:00:00');
CREATE TABLE `item_bundles` (`item` int, `host` int);
INSERT INTO `item_bundles` VALUES (2,1),(3,1),(4,1),(9,1);
";

fn dump() -> String {
    let item = |number: u32, barcode: &str, kept: u32, lost: u32| {
        let subfield =
            |code: char, value: &str| format!("<subfield code=\"{code}\">{value}</subfield>");
        [
            "<datafield tag=\"952\" ind1=\" \" ind2=\" \">".to_owned(),
            subfield('1', &lost.to_string()),
            subfield('7', &kept.to_string()),
            subfield('9', &number.to_string()),
            subfield('a', "FICTRA"),
            subfield('b', "FICTRA"),
            subfield('p', barcode),
            subfield('y', "FICTKIT"),
            "</datafield>".to_owned(),
        ]
        .concat()
    };
    let record = |number: u32, items: &str| {
        format!(
            "INSERT INTO `biblio_metadata` VALUES ({number},{number},'marcxml','MARC21','<record \
             xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader>\
             <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Livro {number}\
             </subfield></datafield>{items}<datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield \
             code=\"c\">{number}</subfield><subfield code=\"d\">{number}</subfield></datafield>\
             </record>');\n"
        )
    };
    let first = record(1, &(item(1, "K", 0, 0) + &item(2, "F2", 3, 0)));
    let second = record(2, &(item(3, "F3", 3, 5) + &item(4, "F4", 2, 1)));
    format!("{HEAD}{first}{second}")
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

fn rows(data: &Path, sql: &str) -> Vec<String> {
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = database.prepare(sql).unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Each Item in a kit, with since when it is missing, and its own statuses.
const KEPT: &str = "\
SELECT x.barcode || ' in ' || h.barcode || ' ' || coalesce(k.missing_since, 'here') || ' '
       || x.not_for_loan || ' ' || x.lost || ' ' || (x.lost_on IS NOT NULL)
FROM kit_items k JOIN items x ON x.id = k.item_id JOIN items h ON h.id = k.kit_id
ORDER BY x.barcode";

#[test]
fn the_items_come_in_their_kit_without_the_numbers_koha_gave_them() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    std::fs::write(&sql, dump()).unwrap();
    let output = elzevir(&["switch-from-koha", "--rehearsal"], &data, &sql);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    let report = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(
        rows(&data, KEPT),
        [
            "F2 in K here 0 0 0",
            "F3 in K 2026-11-10 0 0 0",
            // Its numbers are of its own, and stay.
            "F4 in K here 2 1 1",
        ]
    );
    for line in [
        "Items in a kit: 3 brought, 1 of the kits' Items missing, 0 already brought, 1 left out",
        "  item 9: no Item, or two, with its itemnumber or barcode",
    ] {
        assert!(report.lines().any(|said| said == line), "{line}\n{report}");
    }

    let checked = elzevir(&["verify-koha"], &data, &sql);
    let said = String::from_utf8_lossy(&checked.stdout);
    assert!(
        checked.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    assert!(said.contains("Items in a kit"), "{said}");
}
