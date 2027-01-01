// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold at a terminal (`15`), and the messages that change nothing (`01`, `25`, `19`),
//! against the cases recorded on the Koha oracle by
//! `tools/koha-parity/sip_money_and_holds.pl` (docs/specs/circulation/sip2.md, items 33 to
//! 34). Each case is told by its steps, which the recorder explains.

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, NewInstance, NewRecord, RecordItems};
use elzevir_app::circulation_settings::{OptionName, OptionSet};
use elzevir_app::holds::{GivingUp, PatronHold};
use elzevir_domain::catalog::InstanceId;

use super::sip2_payments::{Exchange, left as money_left, prepare, recording};
use super::sip2_renew_all::{add_patron, choose, circulate};
use super::*;

/// When the terminal asks, as the oracle was told.
const ASKED: &str = "2026-11-26T14:30:05";
const LOGIN: &str = "9300CNterm1|COterminal-secret|CPCentral|";

fn cases() -> Vec<Exchange> {
    let mut cases = recording(&[
        "hold_",
        "cancel_",
        "change_",
        "block",
        "enable",
        "item_update",
    ]);
    for exchange in &mut cases {
        exchange.answer = exchange
            .answer
            .replace("AJTitulo ficticio|", "AJObra|")
            .replace("BSFICTRB|", "BSAnexo|");
    }
    cases
}

/// Another record, without Items.
fn add_title(library: &Library) -> InstanceId {
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Obra".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Obra".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    instance
}

/// The library with the titles of every case.
pub(super) fn setup(dir: &tempfile::TempDir, cases: &[Exchange]) -> Setup {
    let codes: BTreeSet<(bool, String)> = [
        (true, "Central".to_owned()),
        (true, "Anexo".to_owned()),
        (false, "Livros".to_owned()),
    ]
    .into();
    let library = Library::new(dir, &codes, "Central", "Adulto");
    let rules: Vec<RecordedRules> = serde_json::from_str(
        r#"[{"context": {"library_id": "*", "patron_category_id": "*", "item_type_id": "*"},
             "rules": {"issuelength": "14", "maxissueqty": "50", "renewalsallowed": "2",
                       "renewalperiod": "7", "lengthunit": "days",
                       "reservesallowed": "5", "holds_per_record": "1"}}]"#,
    )
    .unwrap();
    library.set_rules(&rules).unwrap();
    for case in cases.chunk_by(|one, next| one.case == next.case) {
        let steps: Vec<&str> = case[0].steps.split("; ").collect();
        let Some(copies) = steps.iter().find_map(|step| step.strip_prefix("title ")) else {
            continue;
        };
        let title = add_title(&library);
        for number in 1..=copies.parse().unwrap() {
            let has =
                |state: &str| i64::from(steps.contains(&format!("{state} {number}").as_str()));
            library.add_item_to(
                title,
                &format!("{}-{number}", case[0].case.0),
                ("Central", "Central"),
                "Livros",
                ItemStatus {
                    not_for_loan: has("notforloan"),
                    lost: has("lost"),
                    withdrawn: has("withdrawn"),
                    ..ItemStatus::default()
                },
            );
        }
    }
    submit(
        &library.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "term1".to_owned(),
            password_hash: hash_password("terminal-secret").unwrap(),
            permissions: with_split_out(
                [Permission::StaffInterface, Permission::OperateDesk].into(),
            ),
        }),
    )
    .unwrap();
    let other = add_patron((&library.store, library.patron), "FICTRA-OTHER");
    Setup {
        patron: library.patron,
        category: library.category,
        other,
        unit: library.branches["Central"],
        annex: library.branches["Anexo"],
        store: Arc::new(library.store),
    }
}

/// How many holds a patron may have on one title.
fn holds_per_record(setup: &Setup, most: &str) {
    circulate(
        setup,
        CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("holds_per_record".to_owned(), Some(most.to_owned()))].into(),
        }),
    );
}

/// `lend <item> me|other`.
pub(super) fn lend(setup: &Setup, patron: PatronId, barcode: &str) {
    circulate(
        setup,
        CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk: setup.unit,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            automatic_renewal: false,
            later_in_list: false,
            chosen_due: None,
            at: zoned(ASKED),
        }),
    );
}

/// `hold <item> me|other [waiting|item|transit]`.
pub(super) fn place(setup: &Setup, patron: PatronId, barcode: &str, how: &str) {
    let Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) = submit(
        &setup.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            patron,
            barcode: barcode.to_owned(),
            level: if how == "item" {
                HoldLevel::Item
            } else {
                HoldLevel::Record
            },
            pickup: if how == "transit" {
                setup.annex
            } else {
                setup.unit
            },
            at: zoned(ASKED),
            send: None,
            by_patron: false,
            from: None,
            until: None,
            note: None,
            exception: None,
        })),
    ) else {
        panic!("no hold");
    };
    if how == "waiting" || how == "transit" {
        circulate(
            setup,
            CirculationCommand::SetHoldAside(HoldAside {
                hold: placed.hold,
                barcode: barcode.to_owned(),
                desk: setup.unit,
                branch_desk: None,
                at: zoned(ASKED),
            }),
        );
    }
}

/// What is left of the charges and the holds of a patron, as the recorder writes it.
fn left(setup: &Setup, patron: PatronId, case: &str) -> String {
    let hold = |hold: &PatronHold| {
        let item = hold.barcode.as_deref().map_or_else(
            || "title".to_owned(),
            |barcode| barcode.replace(&format!("{case}-"), "item"),
        );
        let place = if hold.pickup == "Central" {
            "here"
        } else {
            "there"
        };
        let found = hold.found.map_or("-", Found::code);
        let until = (hold.expires_on).map_or_else(|| "-".to_owned(), |day| day.to_string());
        let asked = if hold.giving_up == GivingUp::Asked {
            " asked"
        } else {
            ""
        };
        format!(
            "hold {} {place} {item} {found} {until}{asked}",
            hold.priority
        )
    };
    let mut parts = vec![money_left(setup, patron)];
    parts.extend(
        setup
            .store
            .holds(patron, date(2026, 11, 20))
            .unwrap()
            .iter()
            .map(hold),
    );
    parts.retain(|part| !part.is_empty());
    parts.join("; ")
}

/// The recorded cases that Elzevir answers otherwise, with its own answer and what it
/// leaves (DEV-0039): what Koha's terminal offers and does not do, and the messages that
/// make Koha end the connection.
fn deviation(case: (&str, &str), message: usize, koha: &Exchange) -> (String, String) {
    let (name, card) = case;
    let done = |pickup: &str, words: &str| {
        format!("161NNOWAA{card}|BR0|{pickup}AB{name}-1|AJObra|AOCentral|AF{words}|")
    };
    let own = |answer: String, left: &str| (answer, left.to_owned());
    match (name, message) {
        // A hold in the queue asks nobody.
        ("cancel_mine", 0) | ("cancel_ask", _) => own(done("", "Hold Cancelled."), ""),
        ("cancel_mine", 1) => own(koha.answer.clone(), ""),
        // The oracle counted the days of the shelf from the day it was recorded.
        ("cancel_waiting_ask", _) => own(
            koha.answer.clone(),
            &koha.left.replace("2027-01-01", "2026-12-03"),
        ),
        ("change_mine", _) => own(done("BSAnexo|", "Hold updated."), "hold 1 there item1 - -"),
        ("change_title", _) => own(done("BSAnexo|", "Hold updated."), "hold 1 there title - -"),
        ("hold_until", _) => own(
            koha.answer.replacen("|BR0", "|BW20991231    235900|BR0", 1),
            "hold 1 here title - 2099-12-31",
        ),
        ("hold_nowhere", _) => own(
            format!("160NNOWAA{card}|AOCentral|AFNo such pickup location.|"),
            "",
        ),
        // The desk refuses these too.
        ("hold_restricted" | "hold_notforloan" | "hold_lost" | "hold_withdrawn", _) => {
            own(format!("160NNOWAA{card}|AOCentral|"), "")
        }
        ("block_nobody", _) => own(
            "24YYYY          000NOWAE|AANOBODY|BLN|AFInvalid cardnumber|AOCentral|".to_owned(),
            "",
        ),
        ("item_update", 1) => own("200NOWABNOTHING|".to_owned(), ""),
        _ => own(koha.answer.clone(), koha.left),
    }
}

#[test]
fn a_terminals_holds_and_blocks_are_answered_as_koha_answers_them() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = cases();
    assert_eq!(recorded.len(), 48);
    let setup = setup(&dir, &recorded);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    choose(
        &setup,
        ChoiceKey::PatronChangesPickup,
        ChoiceValue::OptionSet(OptionSet::of(["pending"]).unwrap()),
    );

    let mut differences = Vec::new();
    for case in recorded.chunk_by(|one, next| one.case == next.case) {
        let (name, card) = &case[0].case;
        let patron = add_patron((&setup.store, setup.patron), card);
        let (titles, others): (Vec<&str>, Vec<&str>) =
            case[0].steps.split("; ").partition(|step| {
                ["title", "lend", "hold", "notforloan", "lost", "withdrawn"]
                    .contains(&step.split(' ').next().unwrap())
            });
        let (asks, others): (Vec<&str>, Vec<&str>) =
            (others.into_iter()).partition(|step| step.contains("HoldCancellationRequestSIP"));
        let asks = if asks.is_empty() { "no" } else { "set_aside" };
        let asks = ChoiceValue::Option(OptionName::declared(asks).unwrap());
        choose(&setup, ChoiceKey::TerminalAsksToCancel, asks);
        let _account = prepare(&setup, &database, patron, &others.join("; "));
        holds_per_record(&setup, "2");
        for step in titles {
            let words: Vec<&str> = step.split(' ').collect();
            let whose = match words.get(2) {
                Some(&"me") => patron,
                _ => setup.other,
            };
            let barcode = format!("{name}-{}", words[1]);
            match words[0] {
                "lend" => lend(&setup, whose, &barcode),
                "hold" => place(&setup, whose, &barcode, words.get(3).unwrap_or(&"")),
                _ => {}
            }
        }
        holds_per_record(&setup, "1");
        for (number, exchange) in case.iter().enumerate() {
            let message = exchange
                .message
                .replace("{card}", card)
                .replace("{here}", "Central")
                .replace("{there}", "Anexo")
                .replace("{item1}", &format!("{name}-1"))
                .replace("{item2}", &format!("{name}-2"));
            let (answers, _) = converse_at(&setup, ASKED, &[LOGIN, "9900302.00", &message]);
            let expected = deviation((name, card), number, exchange);
            let ours = (
                answers[2].replacen(NOW, "NOW", 1),
                left(&setup, patron, name),
            );
            if ours != expected {
                differences.push(format!("{name}\n  want: {expected:?}\n  ours: {ours:?}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// sip2.md, item 33b (Paulo, 2026-12-28): what the library decided for the patron's own holds
/// holds at the terminal too. The audit's probe of finding RES-13 with its assertions inverted.
#[test]
fn a_hold_at_the_terminal_follows_what_the_library_decided_for_the_patrons_own() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = cases();
    let setup = setup(&dir, &recorded);
    let ask = |patron: PatronId, card: &str, case: &str, pickup: &str| -> (String, String) {
        let message = format!("15+20261126    143005AO{pickup}|AA{card}|AB{case}-1|BS{pickup}|");
        let (answers, _) = converse_at(&setup, ASKED, &[LOGIN, "9900302.00", &message]);
        (
            answers[2].replacen(NOW, "NOW", 1),
            left(&setup, patron, case),
        )
    };
    let refused = |card: &str, words: &str| format!("160NNOWAA{card}|AOCentral|AF{words}|");

    // The library chooses where patrons pick up: the hold goes to the patron's own branch.
    choose(
        &setup,
        ChoiceKey::PatronsChoosePickup,
        ChoiceValue::Boolean(false),
    );
    let patron = add_patron((&setup.store, setup.patron), "T1");
    let (answer, holds) = ask(patron, "T1", "hold_shelf", "Anexo");
    assert_eq!(
        answer,
        "161NNOWAAT1|BR0|ABhold_shelf-1|AJObra|AOCentral|\
         AFThe library chooses where this hold is picked up.|"
    );
    assert_eq!(holds, "hold 1 here title - -");
    choose(
        &setup,
        ChoiceKey::PatronsChoosePickup,
        ChoiceValue::Boolean(true),
    );

    // A branch with the title on the shelf is not offered to the patron.
    choose(
        &setup,
        ChoiceKey::PickupWhereOnShelf,
        ChoiceValue::Boolean(false),
    );
    let patron = add_patron((&setup.store, setup.patron), "T2");
    let words = "This title is on the shelf at that pickup location.";
    assert_eq!(
        ask(patron, "T2", "hold_shelf", "Central"),
        (refused("T2", words), String::new())
    );
    let (answer, holds) = ask(patron, "T2", "hold_shelf", "Anexo");
    assert!(answer.starts_with("161N"), "{answer}");
    assert_eq!(holds, "hold 2 there title - -");

    // A card out of date places no hold of its own.
    choose(
        &setup,
        ChoiceKey::ExpiredPatronMayNot,
        ChoiceValue::OptionSet(OptionSet::of(["hold"]).unwrap()),
    );
    let patron = add_patron((&setup.store, setup.patron), "T3");
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    database
        .execute(
            "UPDATE patrons SET expires = '2026-01-31' WHERE id = ?1",
            [patron.0],
        )
        .unwrap();
    assert_eq!(
        ask(patron, "T3", "hold_shelf", "Anexo"),
        (
            refused("T3", "Card out of date. Please see library staff."),
            String::new()
        )
    );
    // Its channel is the patron, not the desk.
    let channels: i64 = database
        .query_row("SELECT count(*) FROM holds WHERE channel = 2", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(channels, 2);
}
