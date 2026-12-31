// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's electronic resources through the whole switch
//! (docs/specs/acquisitions/electronic-resources.md, section 11): the dump is made of the
//! rows that Koha itself wrote, recorded on the oracle with invented data by
//! `tools/koha-parity/electronic_resources.pl`.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

const RECORDED: &str = include_str!("data/koha-electronic-resources-oracle.tsv");

/// What the dump has besides the recording: the people, the vendor, and two records, one
/// with the ISSN of the first title.
const AROUND: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('ERMModule','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `userid` varchar(75),
  `password` varchar(72), `flags` int);
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','FICTRA','ADU',NULL,NULL,NULL),
  (2,'X2','Fictício','FICTRA','ADU','bia',NULL,1);
CREATE TABLE `aqbooksellers` (`id` int, `name` longtext);
INSERT INTO `aqbooksellers` VALUES (1,'Editora Fictícia');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
";

/// The contents of a report of usage, as the script of the recording writes them.
fn counter(months: &str, rows: &[(&str, &str, &str)]) -> String {
    let mut text = "Report_Name,\"Journal Requests\"\nReport_ID,TR_J1\nRelease,5.1\n\
         Institution_Name,\"Biblioteca Fictícia\"\nInstitution_ID,\nMetric_Types,\n\
         Report_Filters,\nReport_Attributes,\nExceptions,\nReporting_Period,\nCreated,\n\
         Created_By,\nRegistry_Record,\n\nTitle,Publisher,Publisher_ID,Platform,DOI,\
         Proprietary_ID,Print_ISSN,Online_ISSN,URI,Metric_Type,Reporting_Period_Total"
        .to_owned();
    writeln!(text, ",{months}").unwrap();
    for (title, metric, uses) in rows {
        let number = if *title == "Revista Igual" { 1 } else { 2 };
        writeln!(
            text,
            "\"{title}\",Editora,,Portal,,P:{number},1234-5679,2345-6789,,{metric},0,{uses}"
        )
        .unwrap();
    }
    text
}

fn record(number: usize, issn: &str) -> String {
    format!(
        "INSERT INTO `biblio_metadata` VALUES ({number},{number},'marcxml','MARC21','<record \
         xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nas a2200000 a 4500</leader>\
         {issn}<datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Revista \
         {number}</subfield></datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield \
         code=\"c\">{number}</subfield><subfield code=\"d\">{number}</subfield></datafield>\
         </record>');\n"
    )
}

/// The columns of a recorded row, each with its value.
type Row<'a> = Vec<(&'a str, &'a str)>;

/// The recorded rows as a dump, each table as it was the last time the recording says it.
fn dump() -> String {
    const UNIQUE: &str = "Unique_Item_Requests";
    const TOTAL: &str = "Total_Item_Requests";
    let mut tables: BTreeMap<&str, (&str, Vec<Row>)> = BTreeMap::new();
    for line in RECORDED.lines().filter(|line| line.starts_with("row\t")) {
        let mut fields = line.split('\t').skip(1);
        let (step, table) = (fields.next().unwrap(), fields.next().unwrap());
        let row = fields.map(|field| field.split_once('=').unwrap()).collect();
        let held = tables.entry(table).or_default();
        if held.0 != step {
            *held = (step, Vec::new());
        }
        held.1.push(row);
    }
    let igual = "Revista Igual";
    let reports = [
        counter(
            "\"Jan 2025\"",
            &[
                (igual, UNIQUE, "10"),
                (igual, TOTAL, "15"),
                ("Revista Mudada", UNIQUE, "0"),
            ],
        ),
        counter(
            "\"Jan 2025\",\"Feb 2025\"",
            &[(igual, UNIQUE, "10,4"), (igual, TOTAL, "15,6")],
        ),
        counter(
            "\"Jan 2025\"",
            &[(igual, UNIQUE, "12"), (igual, TOTAL, "15")],
        ),
    ];
    let mut dump = AROUND.to_owned();
    for (table, (_, rows)) in tables {
        let columns: Vec<String> = (rows.first().into_iter().flatten())
            .map(|(column, _)| format!("`{column}` longtext"))
            .collect();
        let has_file = matches!(table, "erm_counter_files" | "erm_documents");
        let file = if has_file {
            ", `file_content` longblob"
        } else {
            ""
        };
        writeln!(
            dump,
            "CREATE TABLE `{table}` ({}{file});",
            columns.join(", ")
        )
        .unwrap();
        for (at, row) in rows.iter().enumerate() {
            let mut values: Vec<String> = row
                .iter()
                .map(|(column, value)| match (*column, *value) {
                    // What no recorded row says: a title that somebody tied to a record.
                    ("biblio_id", _) if at == 4 => "1".to_owned(),
                    (_, "NULL") => "NULL".to_owned(),
                    _ => format!("'{}'", value.trim_start_matches('#')),
                })
                .collect();
            if table == "erm_counter_files" {
                values.push(format!("'{}'", reports.get(at).unwrap()));
            } else if has_file {
                values.push("'texto inventado'".to_owned());
            }
            writeln!(dump, "INSERT INTO `{table}` VALUES ({});", values.join(",")).unwrap();
        }
    }
    let words = RECORDED
        .lines()
        .filter_map(|line| line.strip_prefix("value\t"));
    dump.push_str(
        "CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
          `authorised_value` varchar(80), `lib` varchar(200), `lib_opac` varchar(200));\n",
    );
    for (id, word) in words.enumerate() {
        let word = word.replace('\t', "','");
        writeln!(
            dump,
            "INSERT INTO `authorised_values` VALUES ({id},'{word}',NULL);"
        )
        .unwrap();
    }
    let issn = "<datafield tag=\"022\" ind1=\" \" ind2=\" \"><subfield code=\"a\">2345-6789\
                </subfield></datafield>";
    dump + &record(1, "") + &record(2, issn)
}

/// The report of the switch of `dump`.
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
fn the_agreements_come_as_koha_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(&dump(), dir);
    assert_eq!(
        rows(
            dir,
            "SELECT a.id || '|' || a.name || '|' || coalesce(v.name, '-') || '|' || a.state || '|' ||
                    a.closed_because || '|' || a.intent || '|' || a.is_perpetual || '|' || a.note
             FROM online_agreements a LEFT JOIN vendors v ON v.id = a.vendor_id ORDER BY a.id"
        ),
        [
            "1|Acordo fictício|Editora Fictícia|active||renew|1|Ver a licença\nTrocou de editora",
            "2|Acordo encerrado|-|closed|Vencido|unsaid|0|",
        ]
    );
    // Over each other, as Koha takes them.
    assert_eq!(
        rows(
            dir,
            "SELECT start_day || '|' || coalesce(end_day, '-') || '|' || coalesce(notice_day, '-')
                    || '|' || note FROM online_agreement_periods ORDER BY position"
        ),
        [
            "2025-01-01|2025-12-31|2025-10-31|Primeiro ano",
            "2025-12-01|-|-|"
        ]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT name || '|' || kind || '|' || role || '|' || coalesce(start_day, '-') || '|' ||
                    paper_at || '|' || address || '|' || note
             FROM online_agreement_terms ORDER BY position"
        ),
        [
            "Licença fictícia|consortium|controlling|2024-01-01|Armário|https://licenca.example/1\
             |Uso em aula.\nSem robôs.\nAssinada",
            "Licença antiga|local|past|-|||Vencido",
        ]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT s.login || '|' || p.role FROM online_agreement_people p
             JOIN staff_accounts s ON s.id = p.staff_id"
        ),
        ["bia|responsible"]
    );
    // Koha writes both sides of a relation; here it is said once.
    assert_eq!(
        rows(
            dir,
            "SELECT agreement_id || '|' || related_id || '|' || kind FROM online_agreement_relations"
        ),
        ["1|2|replaces"]
    );
    assert_eq!(
        rows(dir, "SELECT name || '|' || description FROM purchase_files"),
        ["contrato.txt|Contrato · Pasta 3 · https://documento.example · Original"]
    );
    for line in [
        "agreements about electronic resources: 2 brought, with 1 documents; packages: 2, with 5 \
         titles; reports of usage: 3",
        "the module of the electronic resources is on",
        "agreements with two periods that share a day, to correct when they next change: 1",
        "people of an agreement without an account here, left out: 1",
        "titles tied to the record Koha says: 1",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
}

#[test]
fn a_koha_with_the_module_off_brings_everything_and_leaves_it_off() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(
        &dump().replace("('ERMModule','1')", "('ERMModule','0')"),
        dir,
    );
    let line = "the module of the electronic resources is off, as in Koha";
    assert!(report.lines().any(|found| found == line), "{report}");
    assert_eq!(
        rows(
            dir,
            "SELECT (SELECT count(*) FROM online_titles) || '|' ||
                    (SELECT count(*) FROM online_usage_loads) || '|' ||
                    (SELECT count(*) FROM purchase_files) || '|' ||
                    (SELECT count(*) FROM module_settings WHERE is_on)"
        ),
        // Of the three reports, one took the place of another.
        ["5|2|1|0"]
    );
}

#[test]
fn the_packages_come_with_their_titles_and_the_usage_without_what_was_corrected() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    switched(&dump(), dir);
    assert_eq!(
        rows(
            dir,
            "SELECT p.id || '|' || p.name || '|' || p.content || '|' || p.choice || '|' || p.note
                    || '|' || (SELECT count(*) FROM online_package_agreements WHERE package_id = p.id)
             FROM online_packages p ORDER BY p.id"
        ),
        [
            "1|Periódicos fictícios|both|whole|Do portal|1",
            "2|Livros fictícios|books|title_by_title|external_id: 77|0",
        ]
    );
    // The first by the ISSN of the record, the last by what Koha says.
    assert_eq!(
        rows(
            dir,
            "SELECT t.key || '|' || t.place || '|' || (t.listed ->> 'title') || '|' || t.tie || '|' ||
                    coalesce(m.key, '-')
             FROM online_titles t LEFT JOIN match_keys m
                  ON m.instance_id = t.instance_id AND m.key IN ('1', '2')
             ORDER BY t.key, t.place"
        ),
        [
            "v:A1|0|Revista Igual|found|2",
            "v:A2|0|Revista Mudada|missing|-",
            "v:A2|1|Revista Mudada|missing|-",
            "v:A3|0|Revista Saída|missing|-",
            "v:A4|0|Revista Nova|chosen|1",
        ]
    );
    assert_eq!(
        rows(dir, "SELECT name || '|' || in_use FROM online_platforms"),
        ["Portal fictício|0"]
    );
    // Koha keeps the ten uses of January beside the twelve that corrected them, and sums both.
    let here = rows(
        dir,
        "SELECT u.metric || '|' || u.month || '|' || sum(u.uses) FROM online_usage u
         JOIN online_usage_months m ON m.load_id = u.load_id AND m.month = u.month
         GROUP BY u.metric, u.month ORDER BY u.metric, u.month",
    );
    let there: Vec<String> = (RECORDED.lines())
        .filter_map(|line| line.strip_prefix("usage\t"))
        .map(|line| line.to_ascii_lowercase().replace('\t', "|"))
        .collect();
    let different: Vec<_> = here
        .iter()
        .zip(&there)
        .filter(|(here, there)| here != there)
        .collect();
    assert_eq!(here.len(), there.len());
    assert_eq!(
        different,
        [(
            &"unique_item_requests|2025-01|12".to_owned(),
            &"unique_item_requests|2025-01|22".to_owned()
        )]
    );
}
