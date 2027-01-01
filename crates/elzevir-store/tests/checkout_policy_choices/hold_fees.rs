// SPDX-License-Identifier: GPL-3.0-or-later
//! The fees of holds, charged as Koha charges them (docs/specs/circulation/hold-fees.md).

use elzevir_app::loans::LoanDesk;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::hold_fee::HoldFeeDue;

use super::hold_end::choose;
use super::*;

/// The Items of the recording: two at 1.00, one at 3.00 and one with no rule.
const ITEMS: [(&str, &str); 4] = [
    ("0001", "ONE"),
    ("0002", "ONE"),
    ("0003", "THREE"),
    ("0004", "FREE"),
];

/// Sets the rules of one policy, or of every one.
fn policy_rules(library: &Library, policy: Option<&str>, values: &[(&str, &str)]) {
    let policy = policy.map(|name| {
        let codes = library.store.codes().unwrap();
        let found = codes.policies.iter().find(|policy| policy.name == name);
        found.unwrap().id
    });
    let values = values
        .iter()
        .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
        .collect();
    let scope = RuleScopeKey {
        policy,
        ..RuleScopeKey::default()
    };
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange { scope, values })),
    )
    .unwrap();
}

/// The library of the recording.
fn with_fees(dir: &tempfile::TempDir, third: ItemStatus) -> Library {
    let library = library(dir);
    let names = ["ONE", "THREE", "FREE"].map(|code| NamedCode {
        table: CodeTable::ItemType,
        code: code.to_owned(),
        name: code.to_owned(),
    });
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(names.to_vec())),
    )
    .unwrap();
    for (barcode, policy) in ITEMS {
        let status = if barcode == "0003" {
            third
        } else {
            ItemStatus::default()
        };
        submit(
            &library.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: library.instance,
                item: ItemData {
                    barcode: Some(barcode.to_owned()),
                    status,
                    ..ItemData::new("B1", policy)
                },
            }))),
        )
        .unwrap();
    }
    library.rules(&[
        ("reservesallowed", "10"),
        ("holds_pickup_period", "3"),
        ("maxissueqty", "10"),
        ("issuelength", "14"),
    ]);
    policy_rules(&library, Some("ONE"), &[("hold_fee", "1.00")]);
    policy_rules(&library, Some("THREE"), &[("hold_fee", "3.00")]);
    library
}

/// What the patron was charged as `kind`, as the recording shows it.
fn charged(library: &Library, kind: &str) -> String {
    library.read(&format!(
        "SELECT CASE count(*) WHEN 0 THEN '-' ELSE printf('%.2f', sum(amount) / 100.0) END
         FROM account_lines
         WHERE patron_id = {} AND debit_type = '{kind}'",
        library.patron.0
    ))
}

/// Brings the Items to what the recording names `state`. One that is not to be lent has its
/// state from the start ([`third`]), so it is the only one left on the shelf.
fn bring(library: &Library, state: &str) {
    let lent = |barcode: &str| match state {
        "on the shelf" => false,
        "one on the shelf" => barcode != "0004",
        "on loan" => true,
        _ => barcode != "0003",
    };
    let borrower = library.another_patron("000900", library.central);
    for (barcode, _) in ITEMS.iter().filter(|(barcode, _)| lent(barcode)) {
        library
            .lend_to(borrower, barcode, "2026-11-19T10:00:00-03:00", true)
            .unwrap();
    }
}

/// The state of the third Item.
fn third(state: &str) -> ItemStatus {
    match state.split_once("3 is ") {
        Some((_, "lost")) => ItemStatus {
            lost: 1,
            ..ItemStatus::default()
        },
        Some((_, "for reference")) => desk_statuses::with_status(1),
        Some((_, "on order")) => desk_statuses::with_status(-1),
        _ => ItemStatus::default(),
    }
}

/// Chooses `value`, with the reason a choice that moves money asks for.
pub(super) fn option(library: &Library, choice: ChoiceKey, value: &'static str) {
    change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Option(OptionName(value)),
            row_version: library.store.circulation_row().unwrap().row_version,
            reason: Some("Council of November".to_owned()),
        },
    )
    .unwrap();
}

/// A copy of `library`, whose store is closed, in `dir`: much faster than another one from
/// the start for each recorded hold.
fn copy_of(library: &Closed, dir: &tempfile::TempDir) -> Library {
    let path = dir.path().join("elzevir.db");
    // The database and its write-ahead log.
    for file in std::fs::read_dir(library.dir.path()).unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), dir.path().join(file.file_name())).unwrap();
    }
    Library {
        store: ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap(),
        central: library.central,
        annex: library.annex,
        patron: library.patron,
        instance: library.instance,
        hold_days: Mutex::new((None, None)),
    }
}

/// A library whose store is closed, to be copied.
struct Closed {
    dir: tempfile::TempDir,
    central: BranchId,
    annex: BranchId,
    patron: PatronId,
    instance: InstanceId,
}

/// The library of the recording with its Items in `state`.
fn prepared(state: &str) -> Closed {
    let dir = tempfile::tempdir().unwrap();
    let library = with_fees(&dir, third(state));
    bring(&library, state);
    let (central, annex) = (library.central, library.annex);
    let (patron, instance) = (library.patron, library.instance);
    drop(library);
    Closed {
        dir,
        central,
        annex,
        patron,
        instance,
    }
}

/// One recorded hold, placed and then collected here: what was charged at each moment.
fn place_and_collect(start: &Closed, fields: &[&'static str]) -> (String, String) {
    let [mode, way, on, state, others, per_record, allowed] = fields[..] else {
        panic!("{fields:?}");
    };
    let dir = tempfile::tempdir().unwrap();
    let library = copy_of(start, &dir);
    option(&library, ChoiceKey::HoldFeeMode, mode);
    option(&library, ChoiceKey::TitleHoldFee, way);
    library.rules(&[("reservesallowed", allowed)]);
    match per_record {
        "no rule" => {}
        "no limit" => library.rules(&[("holds_per_record", "")]),
        most => library.rules(&[("holds_per_record", most)]),
    }
    if others == "one" {
        let other = library.another_patron("000901", library.central);
        library
            .hold(other, "0001", HoldLevel::Record, library.central)
            .unwrap();
    }
    let (barcode, level) = match on {
        "the record" => ("0001", HoldLevel::Record),
        "Item 1" => ("0001", HoldLevel::Item),
        "Item 3" => ("0003", HoldLevel::Item),
        "Item 4" => ("0004", HoldLevel::Item),
        other => panic!("{other}"),
    };
    let told = library
        .store
        .hold_fees(library.patron, library.instance, date(2026, 11, 20))
        .unwrap();
    let placed = library
        .hold(library.patron, barcode, level, library.central)
        .unwrap();
    // What the hold form says is what the hold answers.
    let told = told.and_then(|fees| {
        let fee = match level {
            HoldLevel::Record | HoldLevel::Volume => fees.title,
            HoldLevel::Item => {
                let item =
                    library.read(&format!("SELECT id FROM items WHERE barcode = '{barcode}'"));
                fees.items
                    .iter()
                    .find(|(id, _)| *id == ItemId(item))
                    .map(|(_, fee)| *fee)
            }
        };
        Some((fees.due, fee?))
    });
    assert_eq!(placed.fee, told, "{fields:?}");
    let at_the_hold = charged(&library, "RESERVE");
    let now = placed
        .fee
        .filter(|(due, _)| *due == HoldFeeDue::Now)
        .map_or_else(|| "-".to_owned(), |(_, fee)| shown(fee));
    assert_eq!(at_the_hold, now, "{fields:?}");
    // The Items of the other states are never lent in the recording.
    if state.contains("3 is") {
        return (at_the_hold, "-".to_owned());
    }
    let lent: i64 = library.read(&format!(
        "SELECT count(*) FROM loans l JOIN items i ON i.id = l.item_id
         WHERE i.barcode = '{barcode}'"
    ));
    if lent == 1 {
        library
            .give_back(barcode, library.central, "2026-11-21T10:00:00-03:00")
            .unwrap();
    }
    // A debt would ask for an exception.
    settle(&library);
    let out = library
        .lend(barcode, "2026-11-21T11:00:00-03:00", true)
        .unwrap();
    let at_the_checkout = out.hold_fee.map_or_else(|| "-".to_owned(), shown);
    let both = if at_the_hold == "-" {
        &at_the_checkout
    } else {
        &at_the_hold
    };
    assert_eq!(charged(&library, "RESERVE"), *both, "{fields:?}");
    (at_the_hold, at_the_checkout)
}

/// Pays what the patron owes.
fn settle(library: &Library) {
    let owed: i64 = library.read(&format!(
        "SELECT coalesce(sum(outstanding), 0) FROM account_lines WHERE patron_id = {}",
        library.patron.0
    ));
    if owed > 0 {
        pay(library, PaymentKind::Payment, owed, &[]).unwrap();
    }
}

fn shown(Money(cents): Money) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// Every recorded hold is charged as in Koha but the ones of DEV-0037: Koha leaves out the
/// title's fee when the hold itself reaches a limit of the patron, and counts a lost Item.
#[test]
fn a_hold_is_charged_as_koha_charges_it() {
    let recorded = include_str!("../data/koha-hold-fees-oracle.tsv");
    let mut starts = std::collections::BTreeMap::new();
    let (mut same, mut apart) = (0, Vec::new());
    for line in recorded.lines() {
        let Some(line) = line.strip_prefix("placed\t") else {
            continue;
        };
        let fields: Vec<&'static str> = line.split('\t').collect();
        let (asked, koha) = fields.split_at(7);
        let (at_the_hold, at_the_checkout) = {
            let start = starts.entry(asked[3]).or_insert_with(|| prepared(asked[3]));
            place_and_collect(start, asked)
        };
        if [&*at_the_hold, &*at_the_checkout] == koha {
            same += 1;
        } else {
            apart.push(format!(
                "{} {} {}, {} per record, {}: {} not {}",
                asked[0], asked[1], asked[3], asked[5], asked[6], at_the_hold, koha[0]
            ));
        }
    }
    assert_eq!(
        apart,
        [
            "any_time_is_placed highest on loan, 3 is lost, 5 per record, 10: 1.00 not 3.00",
            "not_always highest on loan, no rule per record, 10: 3.00 not -",
            "any_time_is_placed highest on loan, no rule per record, 10: 3.00 not -",
            "not_always highest on loan, 1 per record, 10: 3.00 not -",
            "any_time_is_placed highest on loan, 1 per record, 10: 3.00 not -",
            "any_time_is_placed highest on loan, 5 per record, 1: 3.00 not -",
        ]
    );
    assert_eq!(same, 102);
}

/// The patron of a hold that waited past its last day is charged the rule of the Item's
/// policy; the amount of every scope is the one the switch takes from Koha's preference. The
/// three cases with a blank rule are left out: Koha deletes a blank rule of this kind as it is
/// saved (`can_be_blank`), and so does Elzevir, so only SQL writes one.
#[test]
fn a_hold_not_picked_up_is_charged_as_in_koha() {
    let recorded = include_str!("../data/koha-hold-fees-oracle.tsv");
    let mut cases = 0;
    for line in recorded.lines() {
        let Some(line) = line.strip_prefix("expired\t") else {
            continue;
        };
        let [rule, preference, koha] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        if rule == "blank" {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let library = with_fees(&dir, ItemStatus::default());
        if preference != "blank" {
            library.rules(&[("expire_reserves_charge", preference)]);
        }
        if rule != "none" {
            policy_rules(&library, Some("ONE"), &[("expire_reserves_charge", rule)]);
        }
        choose(
            &library,
            ChoiceKey::ExpireWaitingHolds,
            ChoiceValue::Boolean(true),
        );
        let hold = library
            .hold(library.patron, "0001", HoldLevel::Item, library.central)
            .unwrap();
        let there = (library.central, "2026-11-20T11:00:00-03:00");
        library.set_aside(hold.hold, "0001", there).unwrap();
        expire(&library, "2026-11-24T10:00:00-03:00");
        assert_eq!(charged(&library, "RESERVE_EXPIRED"), koha, "{line}");
        cases += 1;
    }
    assert_eq!(cases, 9);
}

/// Ends the holds past their last day.
fn expire(library: &Library, at: &str) {
    let command = CirculationCommand::ExpireHolds {
        at: format!("{at}[America/Sao_Paulo]").parse().unwrap(),
    };
    submit(&library.store, WriteCommand::Circulation(command)).unwrap();
}

/// A hold that ends in the queue, or that the staff cancel, charges nothing.
#[test]
fn only_a_hold_that_waited_is_charged_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_fees(&dir, ItemStatus::default());
    library.rules(&[("expire_reserves_charge", "2.50")]);
    choose(
        &library,
        ChoiceKey::ExpireWaitingHolds,
        ChoiceValue::Boolean(true),
    );
    library.hold_days.lock().unwrap().1 = Some(date(2026, 11, 22));
    library
        .hold(library.patron, "0001", HoldLevel::Item, library.central)
        .unwrap();
    expire(&library, "2026-11-24T10:00:00-03:00");
    assert_eq!(library.read::<i64>("SELECT count(*) FROM holds"), 0);
    assert_eq!(charged(&library, "RESERVE_EXPIRED"), "-");
}

/// The debit says what it is for: the Item, or the title when no Item is chosen, and the
/// branch of the patron at the hold and of the desk at the checkout.
#[test]
fn the_debit_names_the_title_or_the_item() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_fees(&dir, ItemStatus::default());
    option(&library, ChoiceKey::HoldFeeMode, "any_time_is_placed");
    library
        .hold(library.patron, "0001", HoldLevel::Record, library.annex)
        .unwrap();
    let line = "SELECT coalesce(item_id, 0) || '|' || coalesce(note, '') || '|' || branch_id
                || '|' || outstanding || '|' || (SELECT kind FROM account_offsets
                                                 WHERE debit_id = l.id)
                FROM account_lines l WHERE debit_type IS NOT NULL ORDER BY id DESC LIMIT 1";
    assert_eq!(
        library.read::<String>(line),
        format!("0|Dom Casmurro|{}|300|CREATE", library.central.0)
    );
    option(&library, ChoiceKey::HoldFeeMode, "any_time_is_collected");
    settle(&library);
    library
        .lend("0001", "2026-11-21T11:00:00-03:00", true)
        .unwrap();
    let item: i64 = library.read("SELECT id FROM items WHERE barcode = '0001'");
    assert_eq!(
        library.read::<String>(line),
        format!("{item}||{}|100|CREATE", library.annex.0)
    );
}

/// A library with no rule charges nothing and has nothing to say, whatever the choice.
#[test]
fn without_a_rule_no_hold_has_a_fee() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("reservesallowed", "5")]);
    library.item("0001", ItemStatus::default());
    option(&library, ChoiceKey::HoldFeeMode, "any_time_is_placed");
    assert_eq!(
        library
            .store
            .hold_fees(library.patron, library.instance, date(2026, 11, 20))
            .unwrap(),
        None
    );
    let placed = library
        .hold(library.patron, "0001", HoldLevel::Record, library.central)
        .unwrap();
    assert_eq!(placed.fee, None);
    assert_eq!(library.read::<i64>("SELECT count(*) FROM account_lines"), 0);
}
