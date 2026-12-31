// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library chooses for its terminals, against the cases recorded on the Koha
//! oracle by `tools/koha-parity/sip_choices.pl` (docs/specs/circulation/sip2.md, items 44
//! to 48). Each case is told by its steps, which the recorder explains.

use elzevir_app::circulation_settings::OptionName;
use elzevir_app::patron_messages::{Audience, MessageCommand};
use elzevir_app::patrons::PatronCommand;

use super::sip2_holds::{lend, place, setup};
use super::sip2_payments::{Exchange, prepare, recorded};
use super::sip2_renew_all::{add_patron, choose, circulate};
use super::*;

/// When the terminal asks. The recorder ran on 2026-12-25 whatever the messages say.
const ASKED: &str = "2026-11-26T14:30:05";
const LOGIN: &str = "9300CNterm1|COterminal-secret|CPCentral|";

/// The cases, on the days of this replay.
fn cases() -> Vec<Exchange> {
    let mut cases = recorded(
        include_str!("../data/koha-sip2-choices-oracle.tsv"),
        &[
            "held_", "waiting_", "transit_", "lent_", "message_", "place_",
        ],
    );
    for exchange in &mut cases {
        exchange.answer = exchange
            .answer
            .replace("AJTitulo ficticio|", "AJObra|")
            .replace("20270108    235900", "20261210    235900")
            .replace("20270101    235900", "20261203    235900")
            .replace("25/12/2026: ", "26/11/2026: ")
            .replace("AQFICTRA|", "AQCentral|")
            .replace("APFICTRA|", "APCentral|")
            .replace("BGFICTRA|", "BGCentral|");
    }
    cases
}

/// A preference of the case, as the switch from Koha would save it.
fn prefer(setup: &Setup, name: &str, value: &str) {
    let yes = ChoiceValue::Boolean(value == "1");
    let (key, value) = match name {
        "AllowItemsOnHoldCheckoutSIP" => {
            let named = ["none", "queue", "all"][value.parse::<usize>().unwrap()];
            let named = ChoiceValue::Option(OptionName::declared(named).unwrap());
            (ChoiceKey::TerminalLendsHeldItems, named)
        }
        "AllowItemsOnLoanCheckoutSIP" => (ChoiceKey::TerminalLendsLentItems, yes),
        "SIP2AddOpacMessagesToScreenMessage" => (ChoiceKey::TerminalTellsMessages, yes),
        "UseLocationAsAQInSIP" => (ChoiceKey::TerminalTellsLocation, yes),
        other => panic!("a preference the replay does not know: {other}"),
    };
    choose(setup, key, value);
}

/// `message B|L <text>`.
fn leave_message(setup: &Setup, patron: PatronId, audience: &str, text: &str) {
    let audience = if audience == "B" {
        Audience::Patron
    } else {
        Audience::Desk
    };
    let command = MessageCommand::Write {
        patron,
        audience,
        text: text.replace(" / ", "\n"),
        branch: Some(setup.unit),
        at: zoned(ASKED).timestamp(),
    };
    submit(
        &setup.store,
        WriteCommand::Patrons(PatronCommand::Message(command)),
    )
    .unwrap();
}

/// Who has the Item, how many loans of it ended, and its holds, as the recorder writes it.
fn left(database: &rusqlite::Connection, barcode: &str, me: PatronId) -> String {
    let whose = |patron: i64| if patron == me.0 { "me" } else { "other" };
    let found: Option<(i64, i64)> = database
        .query_row(
            "SELECT id, instance_id FROM items WHERE barcode = ?1",
            [barcode],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok();
    let Some((item, title)) = found else {
        return String::new();
    };
    let lent = database
        .query_row(
            "SELECT patron_id FROM loans WHERE item_id = ?1",
            [item],
            |row| row.get::<_, i64>(0),
        )
        .map_or_else(
            |_| "in".to_owned(),
            |patron| format!("lent {}", whose(patron)),
        );
    let ended: i64 = database
        .query_row(
            "SELECT count(*) FROM returned_loans WHERE item_id = ?1",
            [item],
            |row| row.get(0),
        )
        .unwrap();
    let mut parts = vec![lent, format!("ended {ended}")];
    let mut holds = database
        .prepare(
            "SELECT patron_id, priority, item_id, found FROM holds WHERE instance_id = ?1
             ORDER BY id",
        )
        .unwrap();
    let holds = holds
        .query_map([title], |row| {
            Ok(format!(
                "hold {} {} {} {}",
                whose(row.get(0)?),
                row.get::<_, i64>(1)?,
                row.get::<_, Option<i64>>(2)?.map_or("title", |_| "item"),
                row.get::<_, Option<String>>(3)?.unwrap_or("-".to_owned()),
            ))
        })
        .unwrap();
    parts.extend(holds.map(Result::unwrap));
    parts.join("; ")
}

/// Keeps the Item in the location `name` of its branch.
fn keep_at(setup: &Setup, database: &rusqlite::Connection, barcode: &str, name: &str) {
    database
        .execute(
            "INSERT OR IGNORE INTO sublocations (branch_id, name) VALUES (?1, ?2)",
            rusqlite::params![setup.unit.0, name],
        )
        .unwrap();
    database
        .execute(
            "UPDATE items SET sublocation_id = (SELECT id FROM sublocations WHERE name = ?2)
             WHERE barcode = ?1",
            [barcode, name],
        )
        .unwrap();
}

/// Koha's cart, a location the Item only passes through.
fn pass_through(database: &rusqlite::Connection, barcode: &str) {
    database
        .execute_batch(&format!(
            "INSERT OR IGNORE INTO sublocations (branch_id, name)
                 SELECT home_branch, 'Carrinho' FROM items WHERE barcode = '{barcode}';
             INSERT INTO items_in_passing (item_id, at_sublocation, own_sublocation)
                 SELECT i.id, s.id, i.sublocation_id FROM items i JOIN sublocations s
                 ON s.name = 'Carrinho' WHERE i.barcode = '{barcode}';
             UPDATE items SET sublocation_id =
                 (SELECT id FROM sublocations WHERE name = 'Carrinho')
                 WHERE barcode = '{barcode}';"
        ))
        .unwrap();
}

/// Everything as a library that never answered.
fn start_over(setup: &Setup) {
    for name in ["AllowItemsOnHoldCheckoutSIP", "AllowItemsOnLoanCheckoutSIP"] {
        prefer(setup, name, "0");
    }
    prefer(setup, "SIP2AddOpacMessagesToScreenMessage", "0");
    prefer(setup, "UseLocationAsAQInSIP", "0");
}

#[test]
fn a_terminal_follows_what_the_library_chose_as_koha_does() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = cases();
    assert_eq!(recorded.len(), 33);
    let setup = setup(&dir, &recorded);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();

    // The holder of every case is one patron, whose holds stay.
    circulate(
        &setup,
        CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("reservesallowed".to_owned(), Some("50".to_owned()))].into(),
        }),
    );
    // The recorder left `ManualRenewalPeriodBase` as the oracle had it, and the renewal it
    // recorded counts from the day it was asked, not from the date due.
    let from_today = ChoiceValue::Option(OptionName::declared("now").unwrap());
    choose(&setup, ChoiceKey::RenewalBase, from_today);
    let mut differences = Vec::new();
    for case in recorded.chunk_by(|one, next| one.case == next.case) {
        let (name, card) = &case[0].case;
        let patron = add_patron((&setup.store, setup.patron), card);
        start_over(&setup);
        let barcode = format!("{name}-1");
        for step in case[0].steps.split("; ") {
            let words: Vec<&str> = step.splitn(3, ' ').collect();
            match words[0] {
                "pref" => prefer(&setup, words[1], words[2]),
                "message" => leave_message(&setup, patron, words[1], words[2]),
                "restrict" => drop(prepare(&setup, &database, patron, step)),
                "set" if words[2] == "location CART" => pass_through(&database, &barcode),
                "set" => keep_at(&setup, &database, &barcode, "GERAL"),
                "lend" if words[2] == "me" => lend(&setup, patron, &barcode),
                "lend" => lend(&setup, setup.other, &barcode),
                "hold" => {
                    let (whose, how) = words[2].split_once(' ').unwrap_or((words[2], ""));
                    let holder = if whose == "me" { patron } else { setup.other };
                    place(&setup, holder, &barcode, how);
                }
                "title" => {}
                other => panic!("a step the replay does not know: {other}"),
            }
        }
        for exchange in case {
            let message = exchange
                .message
                .replace("{card}", card)
                .replace("{here}", "Central")
                .replace("{item1}", &barcode);
            let (answers, _) = converse_at(&setup, ASKED, &[LOGIN, "9900302.00", &message]);
            let ours = (
                answers[2].replacen(NOW, "NOW", 1),
                left(&database, &barcode, patron),
            );
            let koha = (exchange.answer.clone(), exchange.left.to_owned());
            // The renewal would keep the due date the loan has: Koha spends it, and here it is
            // refused (DEV-0090).
            if *name == "lent_mine" && ours.0.contains("AFRenewal gives no later due date|") {
                assert!(koha.0.contains("renewing item"), "{koha:?}");
                assert_eq!(ours.1, koha.1);
                continue;
            }
            if ours != koha {
                differences.push(format!("{name}\n  koha: {koha:?}\n  ours: {ours:?}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// The terminal's choice stands by itself: the desk that never lends a held Item, and the
/// one that takes back by itself what someone else has, change nothing at the terminal.
#[test]
fn the_choices_of_the_desk_are_not_the_terminals() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = recorded(
        include_str!("../data/koha-sip2-choices-oracle.tsv"),
        &["held_1", "lent_0"],
    );
    let setup = setup(&dir, &recorded);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let patron = add_patron((&setup.store, setup.patron), "FICTRA1");
    place(&setup, setup.other, "held_1-1", "");
    lend(&setup, setup.other, "lent_0-1");
    for (key, value) in [
        (ChoiceKey::AllowHeldItemCheckout, false),
        (ChoiceKey::AutoReturnCheckedOut, true),
    ] {
        choose(&setup, key, ChoiceValue::Boolean(value));
    }
    let ask = |barcode: &str| {
        let message =
            format!("11YN20261126    14300520261126    143005AOCentral|AAFICTRA1|AB{barcode}|");
        converse_at(&setup, ASKED, &[LOGIN, "9900302.00", &message]).0[2].clone()
    };
    let refused = ask("held_1-1");
    assert!(
        refused.contains("AFItem is reserved for another patron upon return."),
        "{refused}"
    );
    let refused = ask("lent_0-1");
    assert!(
        refused.contains("AFItem checked out to another patron"),
        "{refused}"
    );
    prefer(&setup, "AllowItemsOnHoldCheckoutSIP", "1");
    assert!(ask("held_1-1").starts_with("121N"));
    assert!(left(&database, "held_1-1", patron).starts_with("lent me"));
}

/// Koha never asks about a hold in the queue; a library may choose that the staff confirm
/// every cancellation (item 46).
#[test]
fn the_staff_may_confirm_the_cancellation_of_a_hold_in_the_queue_too() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = recorded(
        include_str!("../data/koha-sip2-choices-oracle.tsv"),
        &["held_1"],
    );
    let setup = setup(&dir, &recorded);
    let patron = add_patron((&setup.store, setup.patron), "FICTRA1");
    place(&setup, patron, "held_1-1", "");
    let every = ChoiceValue::Option(OptionName::declared("every").unwrap());
    choose(&setup, ChoiceKey::TerminalAsksToCancel, every);
    let cancel = "15-20261126    143005AOCentral|AAFICTRA1|ABheld_1-1|";
    for _ in 0..2 {
        let (answers, _) = converse_at(&setup, ASKED, &[LOGIN, "9900302.00", cancel]);
        assert!(answers[2].starts_with("161"), "{}", answers[2]);
        assert!(
            answers[2].contains("AFHold Cancellation Requested.|"),
            "{}",
            answers[2]
        );
    }
    let holds = setup.store.holds(patron, date(2026, 11, 26)).unwrap();
    assert!(holds[0].asked_to_cancel && holds[0].found.is_none());
    assert_eq!(setup.store.queued_requests(None).unwrap().len(), 1);
}

/// Koha: `C4::SIP::ILS::Transaction::Checkout` and `Checkin`, `CircConfirmItemParts`: somebody
/// has to look at the parts, so the terminal neither lends nor takes the Item back
/// (sip2.md, item 53).
#[test]
fn a_terminal_leaves_an_item_whose_parts_are_checked_to_the_desk() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = recorded(
        include_str!("../data/koha-sip2-choices-oracle.tsv"),
        &["held_1"],
    );
    let setup = setup(&dir, &recorded);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let patron = add_patron((&setup.store, setup.patron), "FICTRA1");
    database
        .execute_batch(
            "INSERT OR IGNORE INTO ontology_names(name) VALUES ('note'), ('Note'), ('noteType');
             INSERT INTO statements(id, subject_kind, subject_id, position, property, class, label)
             SELECT 9000, 4, i.id, 90, p.id, c.id, '2 discos'
             FROM items i, ontology_names p, ontology_names c
             WHERE i.barcode = 'held_1-1' AND p.name = 'note' AND c.name = 'Note';
             INSERT INTO statements(parent, position, property, literal)
             SELECT 9000, 0, id, 'accompanying material' FROM ontology_names
             WHERE name = 'noteType';",
        )
        .unwrap();
    let lending = "11YN20261126    14300520261126    143005AOCentral|AAFICTRA1|ABheld_1-1|";
    let returning = "09N20261126    14300520261126    143005APCentral|AOCentral|ABheld_1-1|";
    let ask =
        |message: &str| converse_at(&setup, ASKED, &[LOGIN, "9900302.00", message]).0[2].clone();
    // Off, the parts are nobody's business at the terminal.
    assert!(ask(lending).starts_with("121"));
    assert!(ask(returning).starts_with("101"));
    choose(&setup, ChoiceKey::ConfirmParts, ChoiceValue::Boolean(true));
    let refused = ask(lending);
    assert!(refused.starts_with("120"), "{refused}");
    assert!(
        refused.contains("AFItem must be checked out at a circulation desk"),
        "{refused}"
    );
    lend(&setup, patron, "held_1-1");
    let refused = ask(returning);
    assert!(
        refused.starts_with("100") && refused.contains("CV99|"),
        "{refused}"
    );
    assert!(left(&database, "held_1-1", patron).starts_with("lent me"));
}
