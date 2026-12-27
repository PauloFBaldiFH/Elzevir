// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole acquisitions switch proved on Koha's own rows (koha-verification.md, item 33):
//! `switch-from-koha` on the fictional acquisitions recorded on the oracle, `verify-koha`
//! with no difference left without a cause, and each fund's figures as the Elzevir sums
//! them equal to those Koha's `GetBudgetHierarchy` gave.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use elzevir_app::circulation_settings::CirculationSettingsStore as _;
use elzevir_app::koha_verify::{FundFigures, elzevir_fund_figures};
use elzevir_domain::acquisitions::totals::{FundValues, PriceRounding};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const RECORDING: &str = include_str!("data/koha-acquisitions-whole-oracle.sql");

/// The codes of the copy's active currency, which has none in Koha, and of the fictional
/// one (budgets.md, item 7).
const CURRENCIES: [&str; 4] = ["--currency", "REAL=BRL", "--currency", "FICX=USD"];

fn elzevir(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(args)
        .env_remove("ELZEVIR_SERIAL")
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_owned()
}

/// Every line of `wanted` is a line of `report`.
fn has_lines(report: &str, wanted: &[&str]) {
    for line in wanted {
        assert!(
            report.lines().any(|found| found == *line),
            "{line} not in\n{report}"
        );
    }
}

/// A decimal Koha printed with six places, in millionths.
fn millionths(text: &str) -> i128 {
    let (whole, fraction) = text.split_once('.').unwrap();
    let negative = whole.starts_with('-');
    let value = whole.trim_start_matches('-').parse::<i128>().unwrap() * 1_000_000
        + fraction.parse::<i128>().unwrap();
    if negative { -value } else { value }
}

/// Each fund's figures from `GetBudgetHierarchy`, by `budget_id`, from the `-- fund` lines.
fn koha_figures() -> BTreeMap<String, FundFigures> {
    RECORDING
        .lines()
        .filter_map(|line| line.strip_prefix("-- fund\t"))
        .map(|line| {
            let [
                id,
                _code,
                ordered,
                spent,
                total_ordered,
                total_spent,
                available,
            ] = <[&str; 7]>::try_from(line.split('\t').collect::<Vec<_>>()).unwrap();
            (
                id.to_owned(),
                FundFigures {
                    ordered: millionths(ordered),
                    spent: millionths(spent),
                    total_ordered: millionths(total_ordered),
                    total_spent: millionths(total_spent),
                    available: millionths(available),
                },
            )
        })
        .collect()
}

#[test]
fn koha_s_acquisitions_switch_whole_and_sum_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let dump = path(dir.path(), "dump.sql");
    std::fs::write(&dump, RECORDING).unwrap();
    let with = |command: &'static str| {
        let mut args = vec![command, "--data-dir", &data];
        if command == "switch-from-koha" {
            args.push("--rehearsal");
        }
        args.extend(CURRENCIES);
        args.push(&dump);
        elzevir(&args)
    };

    let switch = with("switch-from-koha");
    let report = text(&switch.stdout);
    assert!(switch.status.success(), "{report}{}", text(&switch.stderr));
    has_lines(
        &report,
        &[
            "currencies: 2 brought, 0 already here",
            "vendors: 2 brought with 2 contacts, 0 already here",
            "budgets: 1 brought with 4 funds, 0 already here",
            "baskets: 4 brought, 0 already here; basket groups: 2 brought, 0 already here",
            "purchase suggestions: 6 brought, 0 found again from an earlier switch; 0 reasons \
             added",
            "order lines: 10 brought, 0 already here; 8 Items, 1 subscriptions, 1 moves between \
             baskets and 2 suggestions linked",
            // The cancelled line's Items, which Koha deleted and left linked.
            "order line Items that did not come or another line has, left off: 2",
            "order line claims: 3 brought for 2 lines, 0 lines already with claims",
            "invoices: 2 brought with 4 adjustments, 0 already here",
            "order line receipts: 4 brought, 0 already here",
            // Letter 85 names the branch's e-mail, and letter 114 is for one branch: both
            // come (notices.md, item 58). A vendor's letter has only the library's text.
            "notice texts: 6 brought from Koha's letters, 0 with the library's text already",
            "notice texts of one branch: 1 brought from Koha's letters, 0 with a text already",
            "letter 118 (claimacquisition ACQCLAIM) left out: it is for one branch and goes to \
             a vendor",
        ],
    );

    let verify = with("verify-koha");
    let report = text(&verify.stdout);
    assert!(verify.status.success(), "{report}{}", text(&verify.stderr));
    has_lines(
        &report,
        &[
            "order lines: 10 in the dump, 10 in the Elzevir, 0 left out with a cause, 0 \
             differences without a cause",
            "invoices: 2 in the dump, 2 in the Elzevir, 0 left out with a cause, 0 differences \
             without a cause",
            "order line claims: 2 in the dump, 2 in the Elzevir, 0 left out with a cause, 0 \
             differences without a cause",
            "notice texts from letters: 11 in the dump, 7 in the Elzevir, 4 left out with a \
             cause, 0 differences without a cause",
            "  a letter left out: it is for one branch and goes to a vendor: 1 (letter id 118)",
            "  a letter left out: it is not for e-mail: 1 (letter id 115)",
            "  a letter left out: it is for one language: 2 (letter id 116, 117)",
            "acquisitions permissions of staff: 3 in the dump, 3 in the Elzevir, 0 left out \
             with a cause, 0 differences without a cause",
            "fund amounts: 4 in the dump, 4 in the Elzevir, 0 left out with a cause, 0 \
             differences without a cause",
        ],
    );
    // Every other table, from branches to the currencies, also matches.
    for line in report
        .lines()
        .filter(|line| line.ends_with("without a cause"))
    {
        assert!(
            line.ends_with(", 0 differences without a cause"),
            "{report}"
        );
    }

    // The funds as the budget's page sums them, with the choices the switch brought: with
    // tax (Koha's default) and to the cent.
    let store = ElzevirStore::open(
        &Path::new(&data).join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let found = store.koha_footprint().unwrap();
    let values = store.policies_in_force().unwrap().technical.fund_values();
    assert_eq!(
        values,
        FundValues {
            include_tax: true,
            rounding: PriceRounding::NearestCent,
        }
    );
    let koha = koha_figures();
    assert_eq!(koha.len(), 4, "one line per fund");
    assert_eq!(elzevir_fund_figures(&found.fund_costs, values), koha);
}

/// A file of an invoice as it was kept: the number, the name, the description and the
/// type; who added it and when; the hash.
type KeptFile = ([String; 4], (Option<i64>, i64), String);

/// The files of invoices come with the switch, once, and are kept among the repository's
/// files (docs/specs/acquisitions/purchase-documents.md, items 12 and 13).
#[test]
fn the_files_of_koha_s_invoices_come_with_them() {
    let dir = tempfile::tempdir().unwrap();
    let (data, dump) = (path(dir.path(), "data"), path(dir.path(), "dump.sql"));
    let files = "CREATE TABLE `misc_files` (`file_id` int(11) NOT NULL, \
         `table_tag` varchar(255) NOT NULL, `record_id` int(11) NOT NULL, \
         `file_name` varchar(255) NOT NULL, `file_type` varchar(255) NOT NULL, \
         `file_description` varchar(255) DEFAULT NULL, `file_content` longblob NOT NULL, \
         `date_uploaded` timestamp NOT NULL);\n\
         INSERT INTO `misc_files` VALUES \
         (1,'aqinvoices',1,'nota.pdf','application/pdf','NF-e','%PDF-1.7','2027-03-10 13:00:00'),\
         (2,'aqinvoices',2,'page.html','text/html',NULL,'<p>','2027-03-10 13:00:00'),\
         (3,'aqinvoices',99,'lost.pdf','application/pdf',NULL,'%PDF-1','2027-03-10 13:00:00'),\
         (4,'aqinvoices',2,'empty.pdf','application/pdf',NULL,'','2027-03-10 13:00:00');\n";
    std::fs::write(&dump, format!("{RECORDING}\n{files}")).unwrap();
    let mut args = vec!["switch-from-koha", "--rehearsal", "--data-dir", &data];
    args.extend(CURRENCIES);
    args.push(&dump);
    let switch = elzevir(&args);
    let report = text(&switch.stdout);
    assert!(switch.status.success(), "{report}{}", text(&switch.stderr));
    has_lines(
        &report,
        &[
            "files of invoices: 2 brought (11 bytes), 0 already here",
            "files of invoices left out: 1: their invoice did not come",
            "files of invoices left out: 1: empty",
        ],
    );
    assert!(!report.contains("nota.pdf"), "a file's name in {report}");
    let database = rusqlite::Connection::open(Path::new(&data).join("elzevir.db")).unwrap();
    let mut statement = database
        .prepare(
            "SELECT i.number, f.name, f.description, f.media_type, f.added_by, f.added_at,
                 lower(hex(f.object_hash))
             FROM purchase_files f JOIN invoices i ON i.id = f.invoice_id ORDER BY f.id",
        )
        .unwrap();
    let kept: Vec<KeptFile> = statement
        .query_map([], |row| {
            Ok((
                [row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?],
                (row.get(4)?, row.get(5)?),
                row.get(6)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let words = |at: usize| {
        let (words, added, _) = kept.get(at).unwrap();
        assert_eq!(*added, (None, 1_804_683_600));
        words.clone()
    };
    assert_eq!(kept.len(), 2);
    assert_eq!(
        words(0),
        ["NF-FIC-I1", "nota.pdf", "NF-e", "application/pdf"]
    );
    assert_eq!(
        words(1),
        ["NF-FIC-I2", "page.html", "", "application/octet-stream"]
    );
    let hash = kept.first().unwrap().2.as_str();
    let object = Path::new(&data)
        .join("repository/objects/sha256")
        .join(hash.get(..2).unwrap())
        .join(hash.get(2..4).unwrap())
        .join(hash);
    assert_eq!(std::fs::read(object).unwrap(), b"%PDF-1.7");
}

/// The additional fields of Koha's baskets and invoices come with their values, once
/// (docs/specs/acquisitions/purchase-fields.md, items 16 and 17).
#[test]
fn the_additional_fields_of_koha_s_baskets_and_invoices_come_with_them() {
    let dir = tempfile::tempdir().unwrap();
    let (data, dump) = (path(dir.path(), "data"), path(dir.path(), "dump.sql"));
    let fields = "CREATE TABLE `additional_fields` (`id` int(11) NOT NULL, `tablename` varchar(255) \
         NOT NULL, `name` varchar(255) NOT NULL, `authorised_value_category` varchar(32), \
         `searchable` tinyint(1) NOT NULL, `repeatable` tinyint(1) NOT NULL);\n\
         INSERT INTO `additional_fields` VALUES (1,'aqbasket','Process',NULL,1,0),\
         (2,'aqinvoices','Commitment',NULL,1,0),(3,'aqorders','Room',NULL,0,0);\n\
         CREATE TABLE `additional_field_values` (`id` int(11) NOT NULL, `field_id` int(11) \
         NOT NULL, `record_table` varchar(255) NOT NULL, `record_id` varchar(80) NOT NULL, \
         `value` varchar(255) NOT NULL);\n\
         INSERT INTO `additional_field_values` VALUES \
         (1,1,'aqbasket','1','23000.1/2027'),(2,2,'aqinvoices','1','2027NE1'),\
         (3,2,'aqinvoices','99','2027NE9'),(4,3,'aqorders','1','Children');\n";
    std::fs::write(&dump, format!("{RECORDING}\n{fields}")).unwrap();
    let mut args = vec!["switch-from-koha", "--rehearsal", "--data-dir", &data];
    args.extend(CURRENCIES);
    args.push(&dump);
    let switch = elzevir(&args);
    let report = text(&switch.stdout);
    assert!(switch.status.success(), "{report}{}", text(&switch.stderr));
    has_lines(
        &report,
        &[
            "fields of baskets and invoices: 2 created, 0 already here; 2 values brought",
            "values left out: 1: their basket or invoice did not come",
        ],
    );
    assert!(!report.contains("2027NE"), "a value in {report}");
    let database = rusqlite::Connection::open(Path::new(&data).join("elzevir.db")).unwrap();
    let kept: Vec<String> = database
        .prepare(
            "SELECT f.name || ': ' || v.text || ' ' || coalesce(i.number, b.id > 0)
             FROM purchase_field_values v JOIN purchase_fields f ON f.id = v.field_id
             LEFT JOIN invoices i ON i.id = v.invoice_id
             LEFT JOIN baskets b ON b.id = v.basket_id ORDER BY v.id",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        kept,
        ["Process: 23000.1/2027 1", "Commitment: 2027NE1 NF-FIC-I1"]
    );
}
