// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's course reserves through the whole switch (docs/specs/circulation/course-reserves.md,
//! items 28 to 30a), with fictional data. The rows of `items` and `course_items` are the ones
//! `tools/koha-parity/course_reserves.pl` recorded on the oracle, one Item for each step in
//! which a course had it; what each must have of its own is what Koha gave back to it when
//! the course was switched off.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::fmt::Write as _;
use std::path::Path;
use std::process::{Command, Output};

const RECORDED: &str =
    include_str!("../../elzevir-domain/tests/data/koha-course-reserves-oracle.tsv");

/// A step of the recording: its case and name, the row of the Item, whether the course is in
/// force, what it asks for and what it stored.
struct Step<'a>([&'a str; 6]);

impl<'a> Step<'a> {
    fn all() -> Vec<Self> {
        (RECORDED.lines())
            .filter(|line| !line.starts_with('#'))
            .map(|line| Step(line.split('\t').collect::<Vec<_>>().try_into().unwrap()))
            .collect()
    }

    /// The five values of the row: type, collection, location, home and holding branch.
    fn row(&self) -> [&'a str; 5] {
        values(self.0[2])
    }

    fn has_item(&self) -> bool {
        self.0[3] != "-" && self.0[0] != "record alone"
    }
}

fn values(text: &str) -> [&str; 5] {
    text.split('/').collect::<Vec<_>>().try_into().unwrap()
}

fn sql(value: &str) -> String {
    match value {
        "-" | "~" => "NULL".to_owned(),
        value => format!("'{value}'"),
    }
}

const HEAD: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('UseCourseReserves','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central'),('FICTRB','Bairro');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200), `lib_opac` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'DEPARTMENT','MAT','Matemática',NULL),
  (2,'TERM','20261','2026/1',NULL),(3,'LOC','RESERVA','Estante de reserva',NULL);
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana','FICTRA','ADU');
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTLONG','Longo'),('FICTCURT','Curto'),('FICTHORA','Por hora');
CREATE TABLE `courses` (`course_id` int, `department` varchar(80), `course_number` varchar(255),
  `section` varchar(255), `course_name` varchar(255), `term` varchar(80), `staff_note` text,
  `public_note` text, `students_count` varchar(20), `enabled` enum('yes','no'));
INSERT INTO `courses` VALUES
  (1,'MAT','MAT 101','A','Cálculo','20261','Da equipe','Do público','40','yes'),
  (2,'MAT','MAT 101','B','Cálculo','20261',NULL,NULL,'uns 30','no');
CREATE TABLE `course_instructors` (`course_id` int, `borrowernumber` int);
INSERT INTO `course_instructors` VALUES (1,1);
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `ccode` varchar(80), `location` varchar(80), `homebranch` varchar(10),
  `holdingbranch` varchar(10));
CREATE TABLE `course_items` (`ci_id` int, `itemnumber` int, `biblionumber` int,
  `itype` varchar(10), `itype_enabled` tinyint(1), `itype_storage` varchar(10),
  `ccode` varchar(80), `ccode_enabled` tinyint(1), `ccode_storage` varchar(80),
  `location` varchar(80), `location_enabled` tinyint(1), `location_storage` varchar(80),
  `homebranch` varchar(10), `homebranch_enabled` tinyint(1), `homebranch_storage` varchar(10),
  `holdingbranch` varchar(10), `holdingbranch_enabled` tinyint(1),
  `holdingbranch_storage` varchar(10), `enabled` enum('yes','no'));
CREATE TABLE `course_reserves` (`cr_id` int, `course_id` int, `ci_id` int, `staff_note` text,
  `public_note` text);
";

fn record(number: usize) -> String {
    format!(
        "INSERT INTO `biblio_metadata` VALUES ({number},{number},'marcxml','MARC21','<record \
         xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader>\
         <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Livro {number}\
         </subfield></datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield \
         code=\"c\">{number}</subfield><subfield code=\"d\">{number}</subfield></datafield>\
         </record>');\n"
    )
}

/// The dump with an Item of its own for each step, all of them in the course that is on when
/// Koha said that the course was in force, and in the one that is off when not. The last
/// record is in the first course with no Item.
fn dump() -> String {
    let mut dump = HEAD.to_owned();
    let steps = Step::all();
    for (step, id) in steps.iter().filter(|step| step.has_item()).zip(1..) {
        let [itype, ccode, location, home, holding] = step.row().map(sql);
        dump.push_str(&record(id));
        writeln!(
            dump,
            "INSERT INTO `items` VALUES ({id},{id},'F{id}',{itype},{ccode},{location},{home},{holding});"
        )
        .unwrap();
        let (asked, stored) = (values(step.0[4]), values(step.0[5]));
        let fields: Vec<String> = (asked.iter().zip(stored))
            .map(|(asked, stored)| {
                let changed = u8::from(*asked != "~");
                format!("{},{changed},{}", sql(asked), sql(stored))
            })
            .collect();
        writeln!(
            dump,
            "INSERT INTO `course_items` VALUES ({id},{id},{id},{},'{}');\n\
             INSERT INTO `course_reserves` VALUES ({id},{},{id},NULL,'Nota {id}');",
            fields.join(","),
            step.0[3],
            if step.0[3] == "yes" { 1 } else { 2 },
        )
        .unwrap();
    }
    dump.push_str(&record(90));
    dump.push_str(
        "INSERT INTO `course_items` VALUES (90,NULL,90,NULL,0,NULL,NULL,0,NULL,NULL,0,NULL,\
         NULL,0,NULL,NULL,0,NULL,'yes');\n\
         INSERT INTO `course_reserves` VALUES (90,1,90,'Pedir outro',NULL),(91,1,91,NULL,NULL);\n",
    );
    dump
}

fn switch(sql: &Path, data: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["switch-from-koha", "--rehearsal", "--data-dir"])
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

/// The values of each Item as Koha's codes: `own` is the Item's row, and with the course's
/// rule over it what it has today.
fn values_of(data: &Path, with_rule: bool) -> Vec<String> {
    let of = |own: &str, rule: &str| {
        if with_rule {
            format!("coalesce({rule}, {own})")
        } else {
            own.to_owned()
        }
    };
    let code = |kind: u8, id: &str| {
        format!(
            "coalesce((SELECT code FROM koha_codes WHERE kind = {kind} AND local_id = {id}), '-')"
        )
    };
    rows(
        data,
        &format!(
            "SELECT i.barcode || ' ' || {} || '/' || {} || '/' || {}
             FROM items i LEFT JOIN course_item_rules r ON r.item_id = i.id
             ORDER BY CAST(substr(i.barcode, 2) AS INTEGER)",
            code(4, &of("i.policy_id", "r.policy_id")),
            code(3, &of("i.collection_id", "r.collection_id")),
            code(2, &of("i.sublocation_id", "r.sublocation_id")),
        ),
    )
}

/// The first three values of a row, as [`values_of`] writes them.
fn said(id: usize, row: [&str; 5]) -> String {
    format!("F{id} {}/{}/{}", row[0], row[1], row[2])
}

#[test]
fn each_item_has_its_own_values_again_and_the_ones_of_the_course_as_a_rule() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    std::fs::write(&sql, dump()).unwrap();
    let output = switch(&sql, &data);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    let report = String::from_utf8_lossy(&output.stdout);

    let steps = Step::all();
    let mut own = Vec::new();
    let mut today = Vec::new();
    for (step, id) in steps.iter().filter(|step| step.has_item()).zip(1..) {
        // What Koha gave back when the course of the same case was switched off.
        let after = (steps.iter())
            .rfind(|other| other.0[0] == step.0[0] && other.0[3] == "no")
            .map_or_else(|| step.row(), Step::row);
        own.push(said(
            id,
            if step.0[3] == "yes" {
                after
            } else {
                step.row()
            },
        ));
        if step.0[3] == "yes" {
            today.push(said(id, step.row()));
        }
    }
    assert!(own.len() > 12 && today.len() > 6, "the recording was read");
    assert_eq!(values_of(&data, false), own, "{report}");
    let with_rule = values_of(&data, true);
    for item in &today {
        assert!(with_rule.contains(item), "{item}\n{with_rule:#?}");
    }
    // The branch goes back to the Item's own, with no rule for it (DEV-0045).
    assert_eq!(
        rows(
            &data,
            "SELECT DISTINCT b.name FROM items i JOIN branches b ON b.id = i.home_branch"
        ),
        ["Central"]
    );
    for line in [
        "the module of the course reserves is on",
        "courses that go on until somebody gives them a last day, which Koha does not have: 1",
        "  MAT 101 Cálculo, 2026/1, A",
        "courses with no instructor, who is asked for when the period is edited: 1",
        "numbers of students that are not a number, left out: 1",
        "reserves of a course or of a title that is not in Koha, left out: 1",
        "items a course sent to another branch: the home branch is their own one again, and no \
         course changes the branch here: 2",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
    assert!(!report.contains("Fict"), "a name in the report");
}

#[test]
fn a_course_comes_as_a_period_without_a_last_day_with_its_list() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    std::fs::write(&sql, dump()).unwrap();
    assert!(switch(&sql, &data).status.success());
    assert_eq!(
        rows(
            &data,
            "SELECT c.department || '|' || c.number || '|' || c.name || '|' || o.term || '|' ||
                    o.class || '|' || coalesce(o.places, '-') || '|' || o.staff_note || '|' ||
                    o.public_note || '|' || o.is_on || '|' || coalesce(o.last_day, '-') || '|' ||
                    coalesce((SELECT group_concat(name) FROM course_instructors
                              WHERE offering_id = o.id), '-')
             FROM course_offerings o JOIN courses c ON c.id = o.course_id ORDER BY o.id",
        ),
        [
            "Matemática|MAT 101|Cálculo|2026/1|A|40|Da equipe|Do público|1|-|Ana Fictícia",
            "Matemática|MAT 101|Cálculo|2026/1|B|-|||0|-|-",
        ]
    );
    assert_eq!(rows(&data, "SELECT name FROM courses").len(), 1);
    // The title with no Item, and those of the Items, each with its note.
    assert_eq!(
        rows(
            &data,
            "SELECT title || '|' || staff_note || public_note FROM course_entries
             WHERE title IN ('Livro 1', 'Livro 90') ORDER BY title",
        ),
        ["Livro 1|Nota 1", "Livro 90|Pedir outro"]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT DISTINCT p.name FROM course_item_rules r
             JOIN sublocations p ON p.id = r.sublocation_id ORDER BY 1",
        ),
        // An Item moved by hand during the course goes on where it was put.
        ["Estante de reserva", "OUTRA"]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT module FROM module_settings WHERE module = 'course_reserves' AND is_on = 1",
        )
        .len(),
        1
    );
}

#[test]
fn a_koha_without_courses_leaves_the_module_off() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    let (head, _) = HEAD.split_once("INSERT INTO `courses`").unwrap();
    let rest = HEAD.split_once("CREATE TABLE `biblio_metadata`").unwrap().1;
    let dump = format!("{head}CREATE TABLE `biblio_metadata`{rest}{}", record(1))
        .replace("'UseCourseReserves','1'", "'UseCourseReserves','0'");
    std::fs::write(&sql, dump).unwrap();
    let output = switch(&sql, &data);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(report.contains("courses: 0 brought"), "{report}");
    assert_eq!(
        rows(
            &data,
            "SELECT module FROM module_settings WHERE module = 'course_reserves' AND is_on = 1",
        )
        .len(),
        0
    );
}
