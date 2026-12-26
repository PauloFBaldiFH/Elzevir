// SPDX-License-Identifier: GPL-3.0-or-later
//! The bin of the sorter a returned Item falls in, against the cases recorded on the Koha
//! oracle by `tools/koha-parity/sip_choices.pl` (docs/specs/circulation/sip2.md, items 49
//! to 52). The rules come as the switch from Koha brings them.

use elzevir_app::koha_migration::plan;
use elzevir_app::patrons::PatronCommand;
use elzevir_app::sip_terminals::{TerminalCommand, TerminalId};
use elzevir_app::sort_bins::{SortRule, SortRuleCommand, SortScope, SortTests, Test};
use elzevir_domain::catalog::PolicyId;
use jiff::civil::date;
use jiff::tz::TimeZone;

use super::sip2_holds::{lend, place, setup};
use super::sip2_payments::{Exchange, recorded};
use super::sip2_renew_all::{add_patron, choose};
use super::*;

const ASKED: &str = "2026-11-26T14:30:05";
const LOGIN: &str = "9300CNterm1|COterminal-secret|CPCentral|";
const RECORDED: &str = include_str!("../data/koha-sip2-choices-oracle.tsv");

/// Koha reads a call number that starts with a letter as the number zero, so it falls among
/// the lowest ones; here it has no number and falls in no range (DEV-0047).
const LETTERS: &str = "bin_number_text";

fn cases() -> Vec<Exchange> {
    let mut cases = recorded(RECORDED, &["bin_"]);
    for exchange in &mut cases {
        exchange.answer = exchange
            .answer
            .replace("AJTitulo ficticio|", "AJObra|")
            .replace("AQFICTRA|", "AQCentral|")
            .replace("CTFICTRA|", "CTCentral|")
            .replace("AQFICTRB|", "AQAnexo|")
            .replace("CTFICTRB|", "CTAnexo|")
            .replace("to FICTRB branch.", "to Anexo branch.");
        if exchange.case.0 == LETTERS {
            assert!(exchange.answer.contains("|CL3|"));
            exchange.answer = exchange.answer.replace("|CL3|", "|");
        }
    }
    cases
}

/// The collections Koha's rules name, in both branches, with their codes.
fn collections(database: &rusqlite::Connection) {
    for name in ["JOVEM", "ADULTO"] {
        database
            .execute(
                "INSERT INTO collections (branch_id, name) SELECT id, ?1 FROM branches",
                [name],
            )
            .unwrap();
        database
            .execute(
                "INSERT INTO koha_codes (kind, local_id, code)
                 SELECT 3, id, name FROM collections WHERE name = ?1",
                [name],
            )
            .unwrap();
    }
}

/// Brings `written`, a preference of the case, as the switch does.
fn bring(setup: &Setup, written: &str) {
    let written = written
        .replace("itype:eq:{here}", "itype:eq:Livros")
        .replace("{here}", "Central")
        .replace("{there}", "Anexo")
        .replace(" / ", "\\n");
    let dump = format!(
        "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
         CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);\n\
         INSERT INTO `systempreferences` VALUES ('SIP2SortBinMapping','{written}');\n"
    );
    let plan = plan(dump.as_bytes(), date(2026, 11, 26), &TimeZone::UTC).unwrap();
    for batch in plan.status_batches() {
        let command = PatronCommand::MigrateKohaStatuses(Box::new(batch));
        submit(&setup.store, WriteCommand::Patrons(command)).unwrap();
    }
}

/// `set 1 <column> <value>`.
fn set(database: &rusqlite::Connection, barcode: &str, step: &str) {
    let (column, value) = step.split_once(' ').unwrap();
    let sql = match column {
        "ccode" => {
            "UPDATE items SET collection_id = (SELECT min(id) FROM collections WHERE name = ?2)
             WHERE barcode = ?1"
        }
        "itemcallnumber" => "UPDATE items SET call_number = ?2 WHERE barcode = ?1",
        "homebranch" => {
            "UPDATE items SET home_branch = (SELECT id FROM branches WHERE name = ?2)
             WHERE barcode = ?1"
        }
        "withdrawn" => "UPDATE items SET withdrawn = ?2 WHERE barcode = ?1",
        other => panic!("a column the replay does not know: {other}"),
    };
    let value = value.replace("{there}", "Anexo");
    assert_eq!(database.execute(sql, [barcode, &value]), Ok(1));
}

#[test]
fn a_returned_item_falls_in_the_bin_koha_says() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = cases();
    assert_eq!(recorded.len(), 20);
    let setup = setup(&dir, &recorded);
    // The recorder ran with `AutomaticItemReturn` off.
    choose(
        &setup,
        ChoiceKey::SendBackAtOnce,
        ChoiceValue::Boolean(false),
    );
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    collections(&database);

    let mut differences = Vec::new();
    for case in recorded.chunk_by(|one, next| one.case == next.case) {
        let (name, card) = &case[0].case;
        let patron = add_patron((&setup.store, setup.patron), card);
        let barcode = format!("{name}-1");
        database.execute("DELETE FROM sip_sort_rules", []).unwrap();
        for step in case[0].steps.split("; ") {
            let words: Vec<&str> = step.splitn(3, ' ').collect();
            match words[0] {
                "pref" if words[1] == "SIP2SortBinMapping" => bring(&setup, words[2]),
                "pref" => {
                    assert_eq!(words[1], "BlockReturnOfWithdrawnItems");
                    let blocks = ChoiceValue::Boolean(true);
                    choose(&setup, ChoiceKey::BlockWithdrawnReturns, blocks);
                }
                "title" => {}
                "lend" => lend(&setup, patron, &barcode),
                "set" => set(&database, &barcode, words[2]),
                "hold" => place(&setup, setup.other, &barcode, ""),
                other => panic!("a step the replay does not know: {other}"),
            }
        }
        for exchange in case {
            let message = exchange
                .message
                .replace("{here}", "Central")
                .replace("{item1}", &barcode);
            let (answers, _) = converse_at(&setup, ASKED, &[LOGIN, "9900302.00", &message]);
            let ours = answers[2].replacen(NOW, "NOW", 1);
            if ours != exchange.answer {
                differences.push(format!(
                    "{name}\n  koha: {}\n  ours: {ours}",
                    exchange.answer
                ));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// The rules a terminal has of its own count alone there, as those of an account of Koha,
/// and a terminal of the first version of the protocol is told no bin.
#[test]
fn a_terminal_with_rules_of_its_own_follows_only_them() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = recorded(RECORDED, &["bin_none"]);
    let setup = setup(&dir, &recorded);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let policy: i64 = database
        .query_row("SELECT policy_id FROM items", [], |row| row.get(0))
        .unwrap();
    let ask = |version: &str| {
        let message = "09N20261126    14300520261126    143005AP|AOCentral|ABbin_none-1|";
        converse_at(&setup, ASKED, &[LOGIN, version, message]).0[2].clone()
    };
    assert!(!ask("9900302.00").contains("|CL"));
    let terminal: i64 = database
        .query_row(
            "SELECT id FROM sip_terminals WHERE name = 'term1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let add = |scope, is, bin: &str| {
        let command = SortRuleCommand::Add(SortRule {
            scope,
            bin: bin.to_owned(),
            tests: SortTests {
                policy: Some(Test {
                    is,
                    value: PolicyId(policy),
                }),
                ..SortTests::default()
            },
        });
        let keeper = keeper(&setup);
        setup
            .store
            .change_terminals(Some(keeper), TerminalCommand::SortRule(command))
            .unwrap();
    };
    add(SortScope::Branch(setup.unit), true, "1");
    assert!(ask("9900302.00").contains("|CL1|"));
    assert!(!ask("9900301.00").contains("|CL"));
    add(SortScope::Terminal(TerminalId(terminal)), false, "9");
    assert!(!ask("9900302.00").contains("|CL"));
    add(SortScope::Terminal(TerminalId(terminal)), true, "8");
    assert!(ask("9900302.00").contains("|CL8|"));
}
