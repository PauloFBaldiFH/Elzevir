// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's overlay rules through the whole switch (docs/specs/catalog/record-matching.md,
//! item 25).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::Command;

const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('MARCOverlayRules','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('CTR','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adult');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictional','CTR','ADU');
CREATE TABLE `marc_overlay_rules` (`id` int, `tag` varchar(255), `module` varchar(127),
  `filter` varchar(255), `add` tinyint(1), `append` tinyint(1), `remove` tinyint(1),
  `delete` tinyint(1));
INSERT INTO `marc_overlay_rules` VALUES (1,'245','source','*',0,0,0,0),
  (2,'6..','source','batchimport',1,1,0,0),(3,'520','source','*',1,1,1,0),
  (4,'250','source','*',1,0,0,0),(5,'245','categorycode','S',1,1,1,1),
  (6,'245','source','z3950',1,1,1,1);
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
";

/// The four answers after the switch of `dump`, and what it reported.
fn switched(dump: &str) -> (String, String) {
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
    let report = String::from_utf8_lossy(&output.stdout).into_owned();
    (answers(&data), report)
}

fn answers(data: &Path) -> String {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT import_protected || '|' || import_fills || '|' || import_joins || '|' ||
                    import_keeps_missing FROM technical_settings",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn the_rules_in_force_become_the_four_answers() {
    let (answers, report) = switched(DUMP);
    assert_eq!(answers, "title|edition|subject,genre_form|summary");
    // That of a category and that of another way in stay in Koha, and are counted.
    assert!(
        report
            .lines()
            .any(|line| line.contains("record overlay rules") && line.contains('2')),
        "{report}"
    );
}

#[test]
fn rules_out_of_force_keep_nothing() {
    let off = DUMP.replace("('MARCOverlayRules','1')", "('MARCOverlayRules','0')");
    assert_eq!(switched(&off).0, "|||");
}
