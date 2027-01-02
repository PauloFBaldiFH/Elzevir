// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's desks through the whole switch (docs/specs/circulation/branch-desks.md, items 16 to
//! 18), with the desks and the holds recorded on the oracle
//! (`koha-copies-and-desks-switch-oracle.tsv`).
#![expect(
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

const ORACLE: &str =
    include_str!("../../elzevir-domain/tests/data/koha-copies-and-desks-switch-oracle.tsv");

const HEAD: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('UseCirculationDesks','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTA','Central'),('FICTB','Bairro');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana','FICTA','ADU');
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTLONG','Longo');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `homebranch` varchar(10), `holdingbranch` varchar(10));
CREATE TABLE `desks` (`desk_id` int, `desk_name` varchar(100), `branchcode` varchar(10));
CREATE TABLE `reserves` (`reserve_id` int, `borrowernumber` int, `biblionumber` int,
  `reservedate` date, `branchcode` varchar(10), `desk_id` int, `priority` int,
  `found` varchar(1), `itemnumber` int, `waitingdate` date, `timestamp` timestamp);
";

/// The rows of the recording that begin with `kind`, without it.
fn recorded(kind: &str) -> Vec<Vec<&'static str>> {
    ORACLE
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|row| row[0] == kind)
        .map(|row| row[1..].to_vec())
        .collect()
}

/// A dump with the recorded desks and open holds, each hold of a title of its own.
fn dump() -> String {
    let mut dump = HEAD.to_owned();
    for (id, desk) in (1..).zip(recorded("desk")) {
        let [name, branch] = desk[..] else {
            panic!("{desk:?}")
        };
        writeln!(
            dump,
            "INSERT INTO `desks` VALUES ({id},{name},'FICT{branch}');"
        )
        .unwrap();
    }
    let holds = recorded("hold");
    let open = holds.iter().filter(|hold| hold[1] == "reserves");
    for (id, hold) in (1..).zip(open) {
        let [case, _, found, pickup, desk] = hold[..] else {
            panic!("{hold:?}")
        };
        // The script's `a` is the first desk, and its `b` the third.
        let desk = match desk {
            "a" => "1",
            "b" => "3",
            none => none,
        };
        let (item, day) = match found {
            "NULL" => ("NULL".to_owned(), "NULL"),
            _ => (id.to_string(), "'2026-12-05'"),
        };
        writeln!(
            dump,
            "INSERT INTO `biblio_metadata` VALUES ({id},{id},'marcxml','MARC21','<record \
             xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader>\
             <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">{case}</subfield>\
             </datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">{id}\
             </subfield><subfield code=\"d\">{id}</subfield></datafield></record>');\n\
             INSERT INTO `items` VALUES ({id},{id},'F{id}','FICTLONG','FICTA','FICTA');\n\
             INSERT INTO `reserves` VALUES ({id},1,{id},'2026-12-01','FICT{pickup}',{desk},1,\
             {found},{item},{day},'2026-12-01 13:00:00');"
        )
        .unwrap();
    }
    dump
}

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

const DESKS: &str = "\
SELECT b.name || ': ' || k.name FROM branch_desks k JOIN branches b ON b.id = k.branch_id
ORDER BY b.name, k.name";

const HOLDS: &str = "\
SELECT coalesce(h.found, '-') || ' ' || coalesce(k.name, '-')
FROM holds h LEFT JOIN branch_desks k ON k.id = h.branch_desk_id ORDER BY h.instance_id";

#[test]
fn the_desks_come_and_each_hold_waits_at_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let report = switched(&dump(), dir.path());
    // Koha has the ground floor twice, and a desk with no name.
    assert_eq!(
        rows(dir.path(), DESKS),
        ["Bairro: Andar", "Central: Some", "Central: Terreo"]
    );
    // In the queue, at its desk, at a desk of another branch, at none, at one that was deleted,
    // and on its way, where Koha keeps the desk it left.
    assert_eq!(
        rows(dir.path(), HOLDS),
        ["- -", "W Terreo", "W -", "W -", "W -", "T -"]
    );
    let line = "desks inside the branches: 3 made, 1 without a name left out, and not made \
                because the branch has the name or did not come: none; holds that wait at a \
                desk: 1";
    assert!(report.lines().any(|said| said == line), "{report}");
}

#[test]
fn with_the_desks_off_in_koha_none_comes() {
    let dir = tempfile::tempdir().unwrap();
    let off = dump().replace("'UseCirculationDesks','1'", "'UseCirculationDesks','0'");
    let report = switched(&off, dir.path());
    assert!(rows(dir.path(), DESKS).is_empty());
    assert_eq!(rows(dir.path(), HOLDS)[1], "W -");
    let line = "desks inside the branches: 5 left out, because UseCirculationDesks is off";
    assert!(report.lines().any(|said| said == line), "{report}");
}
