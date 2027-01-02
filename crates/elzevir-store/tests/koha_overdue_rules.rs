// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's overdue notice triggers through the switch and the daily run, against what
//! Koha's own `overdue_notices.pl` did with the same rows
//! (docs/specs/migration/koha-cutover.md, item 7d).
#![expect(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleBook, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaRulesMigrated, OverdueLeftover, plan};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronOutput, PatronQuery};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::due_notice::{AdvanceNotice, DueNotices};
use elzevir_domain::patron::PatronId;
use elzevir_domain::suspension::RestrictionKind;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

/// Recorded on Koha 26.05.06 by `tools/koha-parity/overdue_triggers.pl`: the rows, and the
/// notices and restrictions of 24 fictional patrons over 16 days.
const ORACLE: &str = include_str!("data/koha-overdue-triggers-oracle.tsv");
const BRANCHES: [&str; 4] = ["FICTA", "FICTB", "FICTC", "FICTD"];
/// The day every loan is due.
const DUE: Date = date(2026, 11, 30);

/// The recorded lines of one kind, by their cells.
fn recorded(kind: &str) -> impl Iterator<Item = Vec<&'static str>> {
    ORACLE.lines().filter_map(move |line| {
        let mut cells = line.split('\t');
        (cells.next() == Some(kind)).then(|| cells.collect())
    })
}

/// A cell of the recording as SQL.
fn sql(cell: &str) -> String {
    match cell {
        "-" => "NULL".to_owned(),
        "*" => "''".to_owned(),
        text => format!("'{text}'"),
    }
}

/// The recorded rows as a dump, with one patron of each category, with and without an
/// e-mail address, at each branch.
fn dump() -> String {
    let mut dump = String::from(
        "CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` longtext);\n\
         CREATE TABLE `categories` (`categorycode` varchar(10), `overduenoticerequired` int);\n\
         CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), \
         `surname` longtext, `email` longtext, `branchcode` varchar(10), \
         `categorycode` varchar(10), `dateexpiry` date);\n\
         CREATE TABLE `overduerules` (`overduerules_id` int, `branchcode` varchar(10), \
         `categorycode` varchar(10), `delay1` int, `letter1` varchar(20), `debarred1` int, \
         `delay2` int, `letter2` varchar(20), `debarred2` int, `delay3` int, \
         `letter3` varchar(20), `debarred3` int);\n\
         CREATE TABLE `overduerules_transport_types` (`letternumber` int, \
         `message_transport_type` varchar(20), `overduerules_id` int);\n",
    );
    let categories: Vec<Vec<&str>> = recorded("category").collect();
    for category in &categories {
        writeln!(
            dump,
            "INSERT INTO `categories` VALUES ('{}',{});",
            category[0], category[1]
        )
        .unwrap();
    }
    let mut number = 0;
    for branch in BRANCHES {
        writeln!(
            dump,
            "INSERT INTO `branches` VALUES ('{branch}','{branch}');"
        )
        .unwrap();
        for category in &categories {
            for email in ["yes", "no"] {
                number += 1;
                let address = if email == "yes" {
                    "'ficticio@example.org'"
                } else {
                    "NULL"
                };
                writeln!(
                    dump,
                    "INSERT INTO `borrowers` VALUES ({number},'{}','Ficticio',{address},\
                     '{branch}','{}','2099-12-31');",
                    card(branch, category[0], email),
                    category[0],
                )
                .unwrap();
            }
        }
    }
    for rule in recorded("rule") {
        let (row, methods) = rule.split_at(12);
        let cells: Vec<String> = row.iter().map(|cell| sql(cell)).collect();
        writeln!(
            dump,
            "INSERT INTO `overduerules` VALUES ({});",
            cells.join(",")
        )
        .unwrap();
        for (level, methods) in (1..).zip(methods) {
            for method in methods.split(',').filter(|method| *method != "-") {
                writeln!(
                    dump,
                    "INSERT INTO `overduerules_transport_types` VALUES ({level},'{method}',{});",
                    row[0]
                )
                .unwrap();
            }
        }
    }
    dump
}

fn card(branch: &str, category: &str, email: &str) -> String {
    format!("{branch}-{category}-{email}")
}

fn the_plan(today: Date) -> KohaPlan {
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    plan(dump().as_bytes(), today, &zone).unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn migrate_rules(store: &ElzevirStore, plan: &KohaPlan) -> KohaRulesMigrated {
    match submit(
        store,
        WriteCommand::Patrons(PatronCommand::MigrateKohaRules(Box::new(
            plan.rules_batch(),
        ))),
    ) {
        WriteOutput::Patrons(PatronOutput::KohaRulesMigrated(done)) => done,
        other => panic!("{other:?}"),
    }
}

/// The library right after the switch, with one loan due on [`DUE`] for every patron, made
/// at the desk of the patron's branch.
fn switched(dir: &tempfile::TempDir, plan: &KohaPlan) -> (ElzevirStore, KohaRulesMigrated) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for batch in plan.batches() {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(batch))),
        );
    }
    let done = migrate_rules(&store, plan);
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::ItemType,
            code: "P1".to_owned(),
            name: "Livros".to_owned(),
        }])),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("maxissueqty".to_owned(), Some("9".to_owned())),
                ("issuelength".to_owned(), Some("14".to_owned())),
            ],
        })),
    );
    let instance = record(&store);
    let branches = store.codes().unwrap().branches;
    for patron in &plan.patrons {
        let desk = branches
            .iter()
            .find(|branch| branch.name == patron.branch)
            .unwrap()
            .id;
        add_item(&store, instance, &patron.cardnumber, &patron.branch);
        let lent = submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron: patron_id(&store, &patron.cardnumber),
                barcode: patron.cardnumber.clone(),
                desk,
                on_site: false,
                confirmed: false,
                exception: None,
                later_in_list: false,
                chosen_due: None,
                keep_loan_period: false,
                automatic_renewal: false,
                at: at(date(2026, 11, 16)),
            })),
        );
        assert!(
            matches!(
                lent,
                WriteOutput::Circulation(CirculationOutput::CheckedOut(_))
            ),
            "{lent:?}"
        );
    }
    (store, done)
}

fn record(store: &ElzevirStore) -> InstanceId {
    match submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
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
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
        other => panic!("{other:?}"),
    }
}

fn add_item(store: &ElzevirStore, instance: InstanceId, barcode: &str, branch: &str) {
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
            elzevir_app::catalog::NewItem {
                instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: branch.to_owned(),
                    holding_branch: branch.to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            },
        ))),
    );
}

fn patron_id(store: &ElzevirStore, cardnumber: &str) -> PatronId {
    store
        .search(
            elzevir_app::staff::StaffId(0),
            &PatronQuery::parse(cardnumber).unwrap(),
        )
        .unwrap()
        .into_iter()
        .find(|patron| patron.cardnumber == cardnumber)
        .unwrap()
        .id
}

fn at(day: Date) -> Zoned {
    day.at(10, 0, 0, 0)
        .to_zoned(TimeZone::get("America/Sao_Paulo").unwrap())
        .unwrap()
}

fn run(store: &ElzevirStore, day: Date) -> usize {
    match submit(
        store,
        WriteCommand::Circulation(CirculationCommand::QueueOverdueNotices { at: at(day) }),
    ) {
        WriteOutput::Circulation(CirculationOutput::OverdueNoticesQueued { queued, .. }) => queued,
        other => panic!("{other:?}"),
    }
}

/// The notices of a day, as `level:method`, by patron.
fn notices(store: &ElzevirStore, day: Date) -> BTreeMap<i64, BTreeSet<String>> {
    let rows = store
        .readers()
        .read(|connection| {
            connection
                .prepare("SELECT patron_id, level, transport FROM notices WHERE day = ?1")?
                .query_map([day.to_string()], |row| {
                    let (level, transport): (i64, String) = (row.get(1)?, row.get(2)?);
                    Ok((row.get(0)?, format!("{level}:{transport}")))
                })?
                .collect::<rusqlite::Result<Vec<(i64, String)>>>()
        })
        .unwrap();
    let mut notices: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
    for (patron, notice) in rows {
        notices.entry(patron).or_default().insert(notice);
    }
    notices
}

/// Lifts the overdue restriction; whether the patron had one.
fn lift(store: &ElzevirStore, patron: PatronId) -> bool {
    store
        .submit(WriteCommand::Circulation(
            CirculationCommand::LiftRestriction {
                patron,
                kind: RestrictionKind::Overdues,
            },
        ))
        .unwrap()
        .wait()
        .is_ok()
}

#[test]
fn the_rules_of_the_switch_send_what_koha_sent_on_each_day() {
    let dir = tempfile::tempdir().unwrap();
    let plan = the_plan(DUE);
    let (store, done) = switched(&dir, &plan);
    assert_eq!((done.overdue_rules, done.overdue_left), (5, Vec::new()));
    assert_eq!(
        plan.overdue_read.left,
        [
            (3, OverdueLeftover::CategoryWithoutNotices),
            (5, OverdueLeftover::CategoryWithoutNotices),
            (6, OverdueLeftover::NoFirstDelay),
        ]
    );
    let mut koha: BTreeMap<(String, i8), (BTreeSet<String>, bool)> = BTreeMap::new();
    for line in recorded("notice") {
        let mut sent: BTreeSet<String> = line[4]
            .split(',')
            // What Koha sends to the phone does not come, and the report says so.
            .filter(|notice| *notice != "-" && !notice.ends_with(":sms"))
            .map(str::to_owned)
            .collect();
        let who = card(line[0], line[1], line[2]);
        // A row Koha skips for want of days still lends its methods to the rule of any
        // branch; the switch leaves the whole row out (item 7d, edge case).
        if (who.as_str(), line[3]) == ("FICTC-FICTX-yes", "7") {
            assert_eq!(sent, BTreeSet::from(["2:print".to_owned()]));
            sent.insert("2:email".to_owned());
        }
        koha.insert((who, line[3].parse().unwrap()), (sent, line[5] == "yes"));
    }
    assert_eq!(koha.len(), 16);
    for days in 1..=16_i8 {
        let day = date(2026, 12, days);
        run(&store, day);
        let mut sent = notices(&store, day);
        for patron in &plan.patrons {
            let id = patron_id(&store, &patron.cardnumber);
            let expected = koha
                .get(&(patron.cardnumber.clone(), days))
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                (sent.remove(&id.0).unwrap_or_default(), lift(&store, id)),
                expected,
                "{} on day {days}",
                patron.cardnumber
            );
        }
    }
}

/// Koha's own `advance_notices.pl` told this patron this morning that the loan is due
/// tomorrow (docs/specs/migration/koha-cutover.md, item 7h).
#[test]
fn the_other_daily_runs_of_the_day_of_the_switch_are_kohas_too() {
    let dir = tempfile::tempdir().unwrap();
    let today = date(2026, 11, 28);
    let plan = the_plan(today);
    let (store, _) = switched(&dir, &plan);
    for card in ["FICTA-FICTX-yes", "FICTC-FICTX-yes"] {
        // Two days before for one patron, one day before for the other.
        let days = if card.starts_with("FICTA") { 2 } else { 1 };
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::SetDueNotices {
                patron: patron_id(&store, card),
                notices: DueNotices {
                    advance: Some(AdvanceNotice::email(days, false)),
                    ..DueNotices::default()
                },
                read: None,
            }),
        );
    }
    let due_soon = |day: Date| match submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::QueueDueNotices { at: at(day) }),
    ) {
        WriteOutput::Circulation(CirculationOutput::DueNoticesQueued { queued, .. }) => queued,
        other => panic!("{other:?}"),
    };
    assert_eq!(due_soon(today), 0);
    // From the next day on, the notices are Elzevir's.
    assert_eq!(due_soon(date(2026, 11, 29)), 1);
}

/// The runs Koha's daily cron makes in every library are held for the day, with or without
/// overdue notice rules; those rules hold their own run.
#[test]
fn the_runs_held_for_the_day_are_those_of_kohas_cron() {
    let held = |rules: bool| {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = the_plan(date(2026, 11, 28));
        if !rules {
            plan.overdue_rules.clear();
        }
        let (store, _) = switched(&dir, &plan);
        store
            .readers()
            .read(|connection| {
                connection
                    .prepare("SELECT name || ' ' || day FROM daily_runs ORDER BY name")?
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<Vec<String>>>()
            })
            .unwrap()
    };
    let others = [
        "auto_renewals 2026-11-28",
        "due_notices 2026-11-28",
        "expiry_notices 2026-11-28",
    ];
    assert_eq!(held(false), others);
    assert_eq!(
        held(true),
        [&others[..], &["overdue_notices 2026-11-28"]].concat()
    );
}

#[test]
fn the_day_of_the_switch_is_kohas_and_the_loans_go_on_from_their_level() {
    let dir = tempfile::tempdir().unwrap();
    // Every loan is 3 days late: Koha sent the first notice of `FICTC` this morning.
    let today = date(2026, 12, 3);
    let plan = the_plan(today);
    let (store, _) = switched(&dir, &plan);
    assert_eq!(run(&store, today), 0);
    assert!(notices(&store, today).is_empty());
    // The next day has only the level of that day, not the ones already past.
    assert_eq!(run(&store, date(2026, 12, 4)), 2);
    let sent = notices(&store, date(2026, 12, 4));
    let level_of = |card: &str| sent.get(&patron_id(&store, card).0).cloned();
    assert_eq!(
        level_of("FICTA-FICTX-yes"),
        Some(BTreeSet::from(["1:email".to_owned()]))
    );
    assert_eq!(level_of("FICTC-FICTX-yes"), None);

    // A rule the library already has is not written over.
    let rules = store.notice_rules().unwrap().overdue;
    let again = migrate_rules(&store, &plan);
    assert_eq!(again.overdue_rules, 0);
    assert_eq!(again.overdue_left.len(), rules.len());
    assert!(
        again
            .overdue_left
            .iter()
            .all(|(_, why)| *why == OverdueLeftover::AlreadyThere)
    );
    assert_eq!(store.notice_rules().unwrap().overdue, rules);
}
