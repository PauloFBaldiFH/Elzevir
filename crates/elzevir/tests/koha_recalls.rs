// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's recalls through the whole switch (docs/specs/migration/koha-circulation.md, items 24
//! to 29), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

const HEAD: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('UseRecalls','1'),('RecallsMaxPickUpDelay','4');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central'),('FICTRB','Bairro');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10), `privacy` int);
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana','FICTRA','ADU',0),
  (2,'X2','Fictício','Beto','FICTRA','ADU',0),(3,'X3','Fictícia','Caio','FICTRA','ADU',0),
  (4,'X4','Fictícia','Dora','FICTRA','ADU',0);
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTLONG','Longo');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `homebranch` varchar(10), `holdingbranch` varchar(10));
INSERT INTO `items` VALUES (1,1,'F1','FICTLONG','FICTRA','FICTRA'),
  (2,1,'F2','FICTLONG','FICTRA','FICTRA'),(3,2,'F3','FICTLONG','FICTRA','FICTRA'),
  (4,2,'F4','FICTLONG','FICTRA','FICTRA'),(5,2,'F5','FICTLONG','FICTRA','FICTRA');
CREATE TABLE `issues` (`issue_id` int, `borrowernumber` int, `itemnumber` int,
  `date_due` datetime, `branchcode` varchar(10), `issuedate` datetime);
INSERT INTO `issues` VALUES (1,1,1,'2026-12-20 23:59:00','FICTRA','2026-11-20 10:00:00'),
  (2,1,2,'2026-12-10 23:59:00','FICTRA','2026-11-20 10:00:00'),
  (3,4,3,'2026-12-10 23:59:00','FICTRA','2026-11-20 10:00:00');
CREATE TABLE `reserves` (`reserve_id` int, `borrowernumber` int, `biblionumber` int,
  `reservedate` date, `branchcode` varchar(10), `priority` int, `found` varchar(1),
  `itemnumber` int, `timestamp` timestamp);
INSERT INTO `reserves` VALUES (1,2,1,'2026-12-01','FICTRA',1,NULL,NULL,'2026-12-01 13:00:00'),
  (2,4,1,'2026-12-05','FICTRA',2,NULL,NULL,'2026-12-05 13:00:00');
CREATE TABLE `recalls` (`recall_id` int, `patron_id` int, `created_date` datetime,
  `biblio_id` int, `pickup_library_id` varchar(10), `completed_date` datetime,
  `notes` mediumtext, `status` varchar(20), `timestamp` timestamp, `item_id` int,
  `waiting_date` datetime, `expiration_date` datetime, `completed` tinyint(1),
  `item_level` tinyint(1));
INSERT INTO `recalls` VALUES
  (1,3,'2026-12-03 09:00:00',1,'FICTRA',NULL,NULL,'requested','2026-12-03 12:00:00',NULL,NULL,NULL,0,0),
  (2,4,'2026-12-06 09:00:00',1,'FICTRA',NULL,NULL,'overdue','2026-12-06 12:00:00',1,NULL,NULL,0,1),
  (3,4,'2026-12-01 09:00:00',2,'FICTRA',NULL,NULL,'requested','2026-12-01 12:00:00',NULL,NULL,NULL,0,0),
  (4,2,'2026-12-01 09:00:00',2,'FICTRA',NULL,NULL,'waiting','2026-12-01 12:00:00',4,'2026-12-05 09:00:00','2026-12-09 09:00:00',0,0),
  (5,2,'2026-12-01 09:00:00',2,'FICTRB',NULL,NULL,'in_transit','2026-12-01 12:00:00',5,NULL,NULL,0,0),
  (6,99,'2026-12-01 09:00:00',2,'FICTRA',NULL,NULL,'requested','2026-12-01 12:00:00',NULL,NULL,NULL,0,0),
  (7,1,'2026-11-01 09:00:00',2,'FICTRA','2026-11-09 09:00:00',NULL,'fulfilled','2026-11-09 12:00:00',3,NULL,NULL,1,0);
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

/// Each hold of a title: its patron, place or state, and the loan it asks back with the day
/// it was asked.
const HOLDS: &str = "\
SELECT i.id || ' ' || p.cardnumber || ' ' || coalesce(h.found, h.priority) || ' '
       || coalesce(x.barcode || ' ' || substr(h.recall_asked_at, 1, 10) || ' '
                   || (h.recall_due_before = l.due), '-')
FROM holds h JOIN patrons p ON p.id = h.patron_id JOIN instances i ON i.id = h.instance_id
     LEFT JOIN loans l ON l.id = h.recall_loan_id LEFT JOIN items x ON x.id = l.item_id
ORDER BY i.id, coalesce(h.found, ''), h.priority, h.id";

#[test]
fn an_open_recall_is_a_hold_in_its_place_that_asks_for_the_loan() {
    let (dir, report) = switch(&dump());
    let data = dir.path().join("data");
    assert_eq!(
        rows(&data, HOLDS),
        [
            "1 X2 1 -",
            // Asked on the 3rd, before the hold of the 5th: any copy, so the one due first.
            "1 X3 2 F2 2026-12-03 1",
            "1 X4 3 -",
            // Asked for that copy.
            "1 X4 4 F1 2026-12-06 1",
            // The only copy on loan is with whoever asked.
            "2 X4 1 -",
            "2 X2 T -",
            "2 X2 W -",
        ]
    );
    for line in [
        "recalls: 3 brought as holds in the queue, 2 as holds set aside or on their way, 0 \
         already brought, 1 left out",
        "  recall_id 1: place 2 of its queue",
        "  recall_id 2: place 4 of its queue",
        "  recall_id 3: place 1 of its queue, and nothing to ask back: no copy it could take is \
         on loan to somebody else",
        "  recall_id 6: patron not migrated",
        "recalls that ended: 1 among the ended holds above, 0 incomplete, left out",
        "the module of the recalls is on",
    ] {
        assert!(report.lines().any(|said| said == line), "{line}\n{report}");
    }
    assert_eq!(
        rows(
            &data,
            "SELECT outcome || ' ' || ended_at || ' ' || (patron_id IS NOT NULL) FROM ended_holds"
        ),
        ["FILLED 2026-11-09T09:00:00+00:00[UTC] 1"]
    );
    // The days a recalled book waits when no rule says so.
    assert_eq!(
        rows(
            &data,
            "SELECT value FROM circulation_rules WHERE kind = 'recall_shelf_time'"
        ),
        ["4"]
    );

    let checked = elzevir(&["verify-koha"], &data, &dir.path().join("koha.sql"));
    let said = String::from_utf8_lossy(&checked.stdout);
    let line = said.lines().find(|line| line.contains("recalls")).unwrap();
    assert!(line.contains('6') && line.contains('5'), "{line}\n{said}");
    assert!(
        checked.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&checked.stderr)
    );
}

#[test]
fn with_the_recalls_off_in_koha_nothing_is_asked_back() {
    let (dir, report) = switch(&dump().replace("'UseRecalls','1'", "'UseRecalls','0'"));
    let data = dir.path().join("data");
    assert_eq!(rows(&data, HOLDS), ["1 X2 1 -", "1 X4 2 -"]);
    assert!(report.contains("the module of the recalls is off, as in Koha"));
    assert!(report.contains("recalls open in a Koha that had them turned off, left there: 6"));
    let rules = "SELECT value FROM circulation_rules WHERE kind = 'recall_shelf_time'";
    assert!(rows(&data, rules).is_empty());
}
