// SPDX-License-Identifier: GPL-3.0-or-later
//! What changes for patrons and Items when a library leaves Koha, said in its language
//! before the switch, on the terminal of the switch and on the page
//! (docs/specs/migration/koha-cutover.md, items 4a, 4b, 7g, 8b, 8c, 11c and 11d; audit of
//! rules, findings KOH-1 to KOH-25). The dump is made up, with one case of each finding.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

use elzevir_app::catalog::CatalogReader;
use elzevir_app::koha_switch_report::SwitchReportReader;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

/// A table with these columns, `mysqldump`'s way, and its rows.
fn table(name: &str, columns: &[&str], rows: &[&str]) -> String {
    let declared: Vec<String> = columns
        .iter()
        .map(|column| format!("  `{column}` longtext"))
        .collect();
    let rows: Vec<String> = rows.iter().map(|row| format!("({row})")).collect();
    format!(
        "CREATE TABLE `{name}` (\n{}\n) ENGINE=InnoDB;\nINSERT INTO `{name}` VALUES {};\n",
        declared.join(",\n"),
        rows.join(",\n")
    )
}

fn record(number: u32, title: &str, item_type: &str) -> String {
    format!(
        "{number},{number},'marcxml','MARC21','<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader>\
         <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">{title}</subfield></datafield>\
         {item_type}<datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">{number}</subfield>\
         <subfield code=\"d\">{number}</subfield></datafield></record>'"
    )
}

/// The library of the made-up dump.
#[expect(clippy::too_many_lines, reason = "the whole dump, in one place")]
fn dump() -> String {
    let patron = |number: u32, category: &str, marks: &str| {
        format!(
            "{number},'C{number}','Leitor{number}','Fict','CTR','{category}','2026-01-10','2099-01-10',{marks}"
        )
    };
    let item = |number: u32, of: u32, branch: &str, item_type: &str| {
        format!("{number},{of},{of},'B{number}',{branch},{branch},{item_type},0")
    };
    [
        "-- Host: localhost    Database: koha_library\n".to_owned(),
        table(
            "branches",
            &["branchcode", "branchname", "pickup_location", "branchnotes"],
            &["'CTR','Central',1,'Fechada na segunda'", "'NRT','Ramal Norte',0,NULL"],
        ),
        table(
            "categories",
            &["categorycode", "description", "enrolmentperiod", "category_type"],
            &["'ADU','Adulto',12,'A'", "'EST','Adulto',12,'X'"],
        ),
        table(
            "itemtypes",
            &["itemtype", "parent_type", "description", "notforloan", "checkinmsg"],
            &[
                "'LIV',NULL,'Livros',0,NULL",
                "'REF',NULL,'Referência',1,NULL",
                "'MID',NULL,'Mídia',0,NULL",
                "'DVD','MID','DVD',0,'Confira o disco'",
                "'CDS','MID','CD de música',0,NULL",
            ],
        ),
        table(
            "borrowers",
            &[
                "borrowernumber",
                "cardnumber",
                "surname",
                "firstname",
                "branchcode",
                "categorycode",
                "dateenrolled",
                "dateexpiry",
                "lost",
                "gonenoaddress",
                "login_attempts",
                "password",
            ],
            &[
                &patron(1, "ADU", "0,0,0,NULL"),
                // Written in another letter case.
                &patron(2, "adu", "1,0,0,NULL"),
                &patron(3, "ADU", "0,1,0,NULL"),
                &patron(4, "EST", "0,0,0,NULL"),
                &patron(
                    5,
                    "ADU",
                    "0,0,-1,'$2a$08$abcdefghijklmnopqrstuuA1B2C3D4E5F6G7H8I9J0K1L2M3N4O5P6'",
                ),
                "6,NULL,'Leitor6','Fict','CTR','ADU','2026-01-10','2099-01-10',0,0,0,NULL",
            ],
        ),
        table(
            "biblio_metadata",
            &["id", "biblionumber", "format", "schema", "metadata"],
            &[
                &record(10, "Dom Casmurro", ""),
                &record(11, "O cortiço", ""),
                &record(12, "Iracema", ""),
            ],
        ),
        table(
            "items",
            &[
                "itemnumber",
                "biblionumber",
                "biblioitemnumber",
                "barcode",
                "homebranch",
                "holdingbranch",
                "itype",
                "notforloan",
            ],
            &[
                &item(100, 10, "'CTR'", "'LIV'"),
                &item(101, 10, "'CTR'", "'REF'"),
                // The record comes without it.
                &item(102, 10, "NULL", "'LIV'"),
                &item(110, 11, "'CTR'", "'liv'"),
                &item(111, 11, "'CTR'", "'DVD'"),
                &item(120, 12, "'NRT'", "'LIV'"),
            ],
        ),
        table(
            "issues",
            &["issue_id", "borrowernumber", "itemnumber", "issuedate", "date_due", "branchcode"],
            &["1,1,100,'2026-12-01 10:00:00','2026-12-15 23:59:00','CTR'"],
        ),
        table(
            "reserves",
            &[
                "reserve_id",
                "borrowernumber",
                "biblionumber",
                "reservedate",
                "branchcode",
                "priority",
                "timestamp",
                "itemtype",
                "lowestPriority",
                "hold_group_id",
            ],
            &[
                // One Item alone of the type.
                "1,3,11,'2026-12-20','CTR',1,'2026-12-20 15:00:00','DVD',0,7",
                "2,1,12,'2026-12-20','CTR',1,'2026-12-20 15:00:00',NULL,1,8",
                // Group 7 lacks record 99. Group 8 has only one survivor. Hold 6 stays independent.
                "3,3,12,'2026-12-20','CTR',2,'2026-12-20 15:00:00',NULL,0,7",
                "4,3,99,'2026-12-20','CTR',1,'2026-12-20 15:00:00',NULL,0,7",
                "5,1,99,'2026-12-20','CTR',2,'2026-12-20 15:00:00',NULL,0,8",
                "6,3,11,'2026-12-20','CTR',2,'2026-12-20 15:00:00',NULL,0,NULL",
            ],
        ),
        table(
            "account_debit_types",
            &["code", "description", "is_system", "restricts_checkouts"],
            &[
                "'XEROX','Fotocópias',0,0",
                "'MANUAL','Manual fee',1,1",
                "'RENT','Rental fee',1,0",
                "'PAYOUT','Payout',1,0",
            ],
        ),
        table(
            "accountlines",
            &[
                "accountlines_id",
                "borrowernumber",
                "amount",
                "amountoutstanding",
                "debit_type_code",
                "description",
                "note",
                "date",
                "timestamp",
            ],
            &[
                "1,1,12.000000,12.000000,'XEROX','24 cópias',NULL,'2026-12-01 12:00:00','2026-12-01 12:00:00'",
                "2,1,30.000000,30.000000,'MANUAL','Capa rasgada','só para a equipe','2026-12-01 12:00:00','2026-12-01 12:00:00'",
            ],
        ),
        table(
            "circulation_rules",
            &["id", "branchcode", "categorycode", "itemtype", "rule_name", "rule_value"],
            &[
                "1,NULL,NULL,NULL,'issuelength','14'",
                "2,NULL,NULL,'MID','maxissueqty','1'",
                "3,NULL,'ADU',NULL,'issuelength','7'",
                "4,NULL,'EST',NULL,'issuelength','30'",
            ],
        ),
        table(
            "systempreferences",
            &["variable", "value"],
            &["'finesMode','production'", "'PatronAnonymizeDelay','365'"],
        ),
        "-- Dump completed\n".to_owned(),
    ]
    .concat()
}

fn elzevir(command: &str, options: &[&str], data: &Path, sql: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .arg(command)
        .args(options)
        .args(["--lang", "pt-BR"])
        .arg("--data-dir")
        .args([data, sql])
        .output()
        .unwrap()
}

/// The text without line breaks, as a person reads it.
fn read(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the library reads of each finding, before and after the switch.
const SAID: [&str; 15] = [
    "Categorias de leitor mantidas separadas apesar do nome em comum: Adulto.",
    "Grupos de reservas incompletos: 1. Grupos que ficaram com menos de duas reservas e não formaram um pedido: 1.",
    "Os dias e as horas do Koha são lidos no fuso America/Sao_Paulo, que a biblioteca escolheu.",
    "A anonimização de leitores com a inscrição vencida vem desligada.",
    "1 exemplar fica no Koha, com o empréstimo e as reservas dele, por estar sem unidade (1) ou sem tipo (0).",
    "O Koha não emprestava nenhum exemplar do tipo Referência.",
    "1 exemplar ficou com a situação \"Não circula\".",
    "1 leitor estava com a carteirinha marcada como perdida no Koha",
    "1 leitor estava com o endereço marcado como errado no Koha",
    "1 carteirinha só contava uso dentro da biblioteca no Koha",
    "1 leitor com a conta bloqueada vem sem a senha",
    "No Koha o limite de empréstimos de Mídia somava estes tipos:",
    "1 agora pede o único exemplar desse tipo.",
    "1 reserva estava marcada no Koha para ficar sempre por último.",
    "1 leitor fica no Koha, com os empréstimos, as reservas e as dívidas dele. Sem número de carteirinha: 1.",
];

#[test]
fn every_loss_is_said_in_portuguese_before_and_after_the_switch() {
    let dir = tempfile::tempdir().unwrap();
    let sql = dir.path().join("library.sql");
    std::fs::write(&sql, dump()).unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    std::fs::write(
        data.join("elzevir.toml"),
        "[library]\ntime_zone = \"America/Sao_Paulo\"\n",
    )
    .unwrap();

    let before = elzevir("report-koha-switch", &[], &data, &sql);
    assert!(before.status.success(), "{}", read(&before.stderr));
    let before = read(&before.stdout);
    let after = elzevir("switch-from-koha", &["--rehearsal"], &data, &sql);
    assert!(after.status.success(), "{}", read(&after.stderr));
    let after = read(&after.stdout);
    for said in SAID {
        assert!(before.contains(said), "before the switch: {said}\n{before}");
        assert!(after.contains(said), "after the switch: {said}\n{after}");
    }
    // What works in another way, and what stays by column, which no step reads (KOH-8).
    assert!(
        before.contains(
            "políticas de circulação com um recado na devolução; aqui o recado não aparece: 1"
        ),
        "{before}"
    );
    assert!(
        before.contains("branches, branchnotes: 1 linha preenchida"),
        "{before}"
    );
    assert!(
        before.contains(
            "linhas da conta de leitores cuja nota, ou o nome de quem registrou, fica no Koha: 1"
        ),
        "{before}"
    );
    // The marks of the branch (KOH-17) and of each kind of debt (KOH-11) come: no loss.
    for kept in ["retirava reserva", "não impediam o empréstimo"] {
        assert!(!before.contains(kept) && !after.contains(kept), "{kept}");
    }
    // Nobody's name, card or debt is in either.
    for private in ["Leitor", "Capa rasgada", "só para a equipe", "24 cópias"] {
        assert!(!before.contains(private), "{private}");
        assert!(!after.contains(private), "{private}");
    }

    check_what_came(&data);
}

/// What the switch wrote, against what the report said.
fn check_what_came(data: &Path) {
    let database = Connection::open(data.join("elzevir.db")).unwrap();
    let rows = |sql: &str| -> Vec<String> {
        let mut statement = database.prepare(sql).unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    // The record of the bad Item came, with the good ones; the type in another letter case
    // is the same type.
    assert_eq!(
        rows(
            "SELECT barcode || ' ' || p.name || ' ' || not_for_loan FROM items
              JOIN circulation_policies p ON p.id = policy_id ORDER BY barcode"
        ),
        [
            "B100 Livros 0",
            "B101 Referência 1",
            "B110 Livros 0",
            "B111 DVD 0",
            "B120 Livros 0"
        ]
    );
    assert_eq!(
        rows(
            "SELECT cardnumber || ': ' || coalesce(r.reason, r.patron_text, '-') FROM patron_restrictions r
              JOIN patrons ON patrons.id = r.patron_id ORDER BY cardnumber"
        ),
        [
            "C2: A carteirinha estava marcada como perdida no Koha.",
            "C3: O endereço estava marcado como errado no Koha.",
            "C4: No Koha, esta carteirinha só contava uso dentro da biblioteca."
        ]
    );
    assert_eq!(
        rows(
            "SELECT p.cardnumber || ' ' || r.value FROM patrons p
              JOIN circulation_rules r ON r.category_id = p.category_id
              WHERE p.cardnumber IN ('C1', 'C4') AND r.kind = 'issuelength' ORDER BY p.cardnumber"
        ),
        ["C1 7", "C4 30"]
    );
    assert_eq!(
        rows(
            "SELECT k.koha_key || ' ' || (h.request_id IS NOT NULL) FROM holds h
              JOIN koha_keys k ON k.kind = 31 AND k.local_id = h.id ORDER BY k.koha_key"
        ),
        ["1 1", "2 0", "3 1", "6 0"]
    );
    assert_eq!(
        rows("SELECT name FROM branches JOIN branches_without_pickup ON branch_id = branches.id"),
        ["Ramal Norte"]
    );
    // The kind the library made says it on its line; the one known here, in the choice.
    assert_eq!(
        rows(
            "SELECT debit_type || ' ' || outstanding || ' ' || coalesce(counts_to_loans, '-')
               FROM account_lines ORDER BY outstanding"
        ),
        ["MANUAL 1200 0", "MANUAL 3000 -"]
    );
    assert_eq!(
        rows("SELECT debts_not_counted FROM circulation_settings"),
        ["RENT"]
    );
    drop(database);

    // The report kept is the one made after the last step, and the screens that make Items
    // know the type from it.
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    assert!(store.latest_switch_report().unwrap().is_some());
    assert!(store.codes().unwrap().not_lent_in_koha.is_empty());
    let codes = store.codes_for_new_items().unwrap();
    let not_lent: Vec<&str> = codes
        .policies
        .iter()
        .filter(|policy| codes.not_lent_in_koha.contains(&policy.id))
        .map(|policy| policy.name.as_str())
        .collect();
    assert_eq!(not_lent, ["Referência"]);
}
