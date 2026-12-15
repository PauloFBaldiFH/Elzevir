// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewal, expiry, closing and reopening of fictional subscriptions, recorded on the Koha
//! oracle with `tools/koha-parity/serials_renewal.pl`
//! (docs/specs/serials/renewal-and-expiry.md, item 23). Koha's subscriptions come through
//! the switch with their first issues; each is renewed here as `ReNewSubscription` renewed
//! it there. The end dates before and after the renewal, the answers of `abouttoexpire`,
//! `HasSubscriptionExpired` and `HasSubscriptionStrictlyExpired` after each issue Koha
//! added and after the renewal, and the issues' states after closing and reopening must be
//! Koha's.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::koha_migration::plan;
use elzevir_app::patrons::PatronCommand;
use elzevir_app::serial_issues::{Issue, IssueCommand, IssueId, IssueOutput, SerialIssues};
use elzevir_app::serials::{SerialCommand, SerialSettings};
use elzevir_app::staff::StaffId;
use elzevir_app::subscription_expiry::expiry_of;
use elzevir_app::subscription_search::SubscriptionState;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::serial::frequency::{Count, FrequencyRule};
use elzevir_domain::serial::receiving::IssueState;
use elzevir_domain::serial::renewal::{Expiry, RenewalForm};
use elzevir_domain::serial::subscription::LengthUnit;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use rusqlite::Connection;

const RECORDING: &str = include_str!("data/koha-renewal-oracle.tsv");
const LIBRARIAN: StaffId = StaffId(1);

/// The tables a Koha dump needs besides the recorded ones: one fictional patron, as a
/// dump without patrons is refused, and the fictional branch.
const PREFIX: &str = "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `branches` (`branchcode` text, `branchname` text);
INSERT INTO `branches` VALUES ('FIC','Biblioteca Ficticia');
";

/// Koha's three answers: `abouttoexpire`, `HasSubscriptionExpired` and
/// `HasSubscriptionStrictlyExpired`.
type Answers = (i64, i64, i64);

/// One subscription of the recording.
#[derive(Debug, Default)]
struct Scenario {
    koha_id: String,
    /// The end date `NewSubscription` stored.
    end: Option<Date>,
    /// The issues by the stage Koha added them at, planned and published.
    issues: Vec<(usize, Option<Date>, Option<Date>)>,
    /// The answers after creation (stage 0) and after each added issue.
    answers: BTreeMap<usize, Answers>,
    /// `ReNewSubscription`'s start, unit, count and the end date it stored.
    renewal: Option<(Date, LengthUnit, i64, Option<Date>)>,
    /// The answers after the renewal.
    renewed: Option<Answers>,
}

/// What the oracle recorded.
#[derive(Debug, Default)]
struct Recording {
    today: Option<Date>,
    biblionumber: String,
    sql: String,
    scenarios: BTreeMap<String, Scenario>,
    /// Koha's number of the subscription closed and reopened.
    closing: String,
    /// The closing subscription's issues after each stage: number and Koha status.
    states: BTreeMap<String, Vec<(String, i64)>>,
}

fn day(text: &str) -> Option<Date> {
    (!text.is_empty()).then(|| text.parse().unwrap())
}

fn unit(text: &str) -> LengthUnit {
    match text {
        "issues" => LengthUnit::Issues,
        "weeks" => LengthUnit::Weeks,
        "months" => LengthUnit::Months,
        other => panic!("unknown unit {other}"),
    }
}

fn recording() -> Recording {
    let mut recording = Recording::default();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let field = |index: usize| fields.get(index).copied().unwrap_or_default();
        let number = |index: usize| field(index).parse::<i64>().unwrap();
        let label = field(1).to_owned();
        match fields[0] {
            "adds-suggestion" => {}
            "today" => recording.today = day(field(1)),
            "biblionumber" => recording.biblionumber = label,
            "sql" => {
                recording.sql.push_str(field(1));
                recording.sql.push('\n');
            }
            "subscription" if label == "closing" => field(2).clone_into(&mut recording.closing),
            "subscription" => {
                let scenario = recording.scenarios.entry(label).or_default();
                field(2).clone_into(&mut scenario.koha_id);
                scenario.end = day(field(8));
            }
            "issue" => {
                let stage = field(2).parse().unwrap();
                let scenario = recording.scenarios.get_mut(&label).unwrap();
                scenario.issues.push((stage, day(field(3)), day(field(4))));
            }
            "answers" => {
                let answers = (number(3), number(4), number(5));
                let scenario = recording.scenarios.get_mut(&label).unwrap();
                if field(2) == "renewed" {
                    scenario.renewed = Some(answers);
                } else {
                    scenario.answers.insert(field(2).parse().unwrap(), answers);
                }
            }
            "renewal" => {
                let scenario = recording.scenarios.get_mut(&label).unwrap();
                scenario.renewal = Some((
                    day(field(2)).unwrap(),
                    unit(field(3)),
                    number(4),
                    day(field(5)),
                ));
            }
            "states" => {
                let pairs = fields[2..]
                    .chunks(2)
                    .map(|pair| (pair[0].to_owned(), pair[1].parse().unwrap()))
                    .collect();
                recording.states.insert(label, pairs);
            }
            other => panic!("unknown line {other}"),
        }
    }
    recording
}

/// A minimal MARC record of the subscriptions' title, with Koha's `999$c`.
fn marc(biblionumber: &str) -> Vec<u8> {
    let data = |tag: [u8; 3], subfields: &[(u8, &str)]| Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    };
    let mut out = Vec::new();
    Record {
        leader: *b"00000nas a2200000 a 4500",
        fields: vec![
            data(*b"245", &[(b'a', "Revista ficticia renovada")]),
            data(*b"999", &[(b'c', biblionumber)]),
        ],
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library with the record, Koha's branch, frequencies and patterns, and every
/// subscription and its issues switched; their Elzevir numbers by Koha number.
fn library(
    recording: &Recording,
) -> (
    tempfile::TempDir,
    ElzevirStore,
    BTreeMap<String, SubscriptionId>,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let plan = plan(
        format!("{PREFIX}{}", recording.sql).as_bytes(),
        date(2026, 12, 14),
        &TimeZone::UTC,
    )
    .unwrap();
    for batch in plan.batches() {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(batch))),
        );
    }
    let (serials, _) = plan.serials_batch();
    submit(
        &store,
        WriteCommand::Serials(SerialCommand::MigrateKoha {
            batch: Box::new(serials),
        }),
    );
    let options = ImportOptions {
        origin: Some("test-koha".into()),
        ..ImportOptions::default()
    };
    let report = import_marc21(&*marc(&recording.biblionumber), &store, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'),
             (1, 'edit_subscriptions'), (1, 'renew_subscriptions');",
    )
    .unwrap();
    db.execute(
        "INSERT OR IGNORE INTO match_keys (rule, key, instance_id)
         SELECT ?1, ?2, id FROM instances",
        rusqlite::params![MatchRule::KohaBiblionumber.code(), recording.biblionumber],
    )
    .unwrap();
    let (subscriptions, read) = plan.subscriptions_batch();
    assert!(read.refused.is_empty(), "{read:?}");
    let mut ids = BTreeMap::new();
    for subscription in subscriptions {
        let koha_id = subscription.koha_id.to_string();
        let WriteOutput::Subscriptions(SubscriptionOutput::Switched { id, .. }) = submit(
            &store,
            WriteCommand::Subscriptions(SubscriptionCommand::MigrateKoha {
                subscription: Box::new(subscription),
                at: jiff::Timestamp::UNIX_EPOCH,
            }),
        ) else {
            panic!("subscription {koha_id} did not come")
        };
        ids.insert(koha_id, id);
    }
    let (batch, read) = plan.issues_batch();
    assert!(read.left_out.is_empty(), "{read:?}");
    for issues in batch {
        let WriteOutput::Issues(IssueOutput::Switched(_)) = submit(
            &store,
            WriteCommand::Issues(IssueCommand::MigrateKoha(Box::new(issues))),
        ) else {
            panic!("the issues did not come")
        };
    }
    (dir, store, ids)
}

/// The recorded issues up to `stage`, as Elzevir holds them; only the dates matter.
fn issues_until(scenario: &Scenario, stage: usize) -> Vec<Issue> {
    scenario
        .issues
        .iter()
        .filter(|(added, _, _)| *added <= stage)
        .zip(1..)
        .map(|((_, planned, published), id)| Issue {
            id: IssueId(id),
            state: IssueState::Arrived,
            planned: *planned,
            published: *published,
            in_unit: Count::ONE,
            values: [id, 0, 0],
            number: None,
            published_on: None,
            note: None,
            row_version: 1,
            items: 0,
        })
        .collect()
}

/// Elzevir's three answers, as Koha's numbers.
fn answers(
    store: &ElzevirStore,
    id: SubscriptionId,
    rule: FrequencyRule,
    issues: &[Issue],
    today: Date,
) -> Answers {
    let subscription = store.subscription(id).unwrap().unwrap();
    let expiry = expiry_of(&subscription, rule, issues).unwrap();
    let strict =
        SubscriptionState::of(false, subscription.end_date, today) == SubscriptionState::Expired;
    (
        i64::from(expiry != Expiry::Running),
        i64::from(expiry == Expiry::Expired),
        i64::from(strict),
    )
}

/// The frequency rule of subscription `id`.
fn rule_of(store: &ElzevirStore, id: SubscriptionId) -> FrequencyRule {
    let subscription = store.subscription(id).unwrap().unwrap();
    store
        .frequencies()
        .unwrap()
        .into_iter()
        .find(|frequency| frequency.id == subscription.draft.frequency)
        .unwrap()
        .rule
}

#[test]
fn renewal_and_expiry_answer_as_koha_does() {
    let recording = recording();
    let today = recording.today.unwrap();
    let (_dir, store, ids) = library(&recording);
    let mut checked = 0;
    for (label, scenario) in &recording.scenarios {
        let id = ids[&scenario.koha_id];
        let subscription = store.subscription(id).unwrap().unwrap();
        assert_eq!(subscription.end_date, scenario.end, "{label}: end date");
        let rule = rule_of(&store, id);
        for (stage, koha) in &scenario.answers {
            let issues = issues_until(scenario, *stage);
            let elzevir = answers(&store, id, rule, &issues, today);
            assert_eq!(elzevir, *koha, "{label} after issue {stage}");
            checked += 1;
        }
        let (start, unit, count, koha_end) = scenario.renewal.unwrap();
        // An irregular renewal asks for its end date (item 6, a deviation): Koha kept the
        // old one, so the same date is typed here.
        let end = (rule == FrequencyRule::Irregular)
            .then_some(koha_end)
            .flatten();
        let renewed = Subscriptions::change(
            &store,
            LIBRARIAN,
            SubscriptionCommand::Renew {
                id,
                row_version: subscription.row_version,
                form: RenewalForm {
                    start: Some(start),
                    length: Some((unit, count)),
                    end,
                },
                today,
                suggestion: None,
            },
        );
        assert!(renewed.is_ok(), "{label}: {renewed:?}");
        let after = store.subscription(id).unwrap().unwrap();
        assert_eq!(after.end_date, koha_end, "{label}: end date after renewal");
        assert_eq!(after.renewed_on, Some(today), "{label}");
        let every = issues_until(scenario, usize::MAX);
        let elzevir = answers(&store, id, rule, &every, today);
        assert_eq!(Some(elzevir), scenario.renewed, "{label} after renewal");
        checked += 1;
    }
    let recorded = RECORDING
        .lines()
        .filter(|line| line.starts_with("answers\t"))
        .count();
    assert_eq!(checked, recorded, "every recorded answer is checked");
}

/// The issues of `id` as Koha's numbers and statuses, oldest first.
fn states(store: &ElzevirStore, id: SubscriptionId) -> Vec<(String, i64)> {
    let mut issues = store.issues(id).unwrap();
    issues.sort_by_key(|issue| issue.id);
    issues
        .iter()
        .map(|issue| {
            (
                issue
                    .number
                    .clone()
                    .unwrap_or_else(|| format!("No. {}", issue.values[0])),
                i64::from(issue.state.koha_code()),
            )
        })
        .collect()
}

#[test]
fn closing_and_reopening_change_the_issues_as_koha_does() {
    let recording = recording();
    let (_dir, store, ids) = library(&recording);
    let id = ids[&recording.closing];
    // Koha lists its issues oldest first by number; Elzevir by id.
    let sorted = |mut states: Vec<(String, i64)>| {
        states.sort();
        states
    };
    assert_eq!(
        sorted(states(&store, id)),
        sorted(recording.states["open"].clone())
    );
    for (stage, command) in [("closed", true), ("reopened", false)] {
        let row_version = store.subscription(id).unwrap().unwrap().row_version;
        let command = if command {
            SubscriptionCommand::Close { id, row_version }
        } else {
            SubscriptionCommand::Reopen { id, row_version }
        };
        Subscriptions::change(&store, LIBRARIAN, command).unwrap();
        assert_eq!(
            sorted(states(&store, id)),
            sorted(recording.states[stage].clone()),
            "{stage}"
        );
    }
}
