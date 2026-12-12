// SPDX-License-Identifier: GPL-3.0-or-later
//! Who is alerted of a new serial issue, recorded on the Koha oracle with
//! `tools/koha-parity/serials_alerts.pl` (docs/specs/serials/history-and-alerts.md,
//! items 26 and 31): Koha's two subscriptions, one naming the letter `SERIAL_ALERT` and one
//! none, come through the switch with their first expected issue, their fictional patrons
//! and the patrons' requests; each step of Koha's receiving page and "generate next" is
//! sent as the same change here. After each step the issues must be Koha's, the issues
//! alerted must be those Koha alerted, and the e-mails queued must go to the patrons Koha
//! e-mailed. A patron with no address gets a failed notice where Koha skips the patron
//! (item 28, a deviation).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::koha_migration::plan;
use elzevir_app::patrons::PatronCommand;
use elzevir_app::serial_issues::{
    Generate, Issue, IssueChange, IssueCommand, IssueOutput, SerialIssues,
};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::serials::SerialCommand;
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionId, SubscriptionOutput};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::serial::names::{NameTable, Numbering};
use elzevir_domain::serial::numbering::CalendarNames;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use rusqlite::Connection;

const RECORDING: &str = include_str!("data/koha-serial-alerts-oracle.tsv");
const LIBRARIAN: StaffId = StaffId(1);

/// One submission of Koha's receiving page or of "generate next".
#[derive(Debug)]
enum Step {
    /// An issue changed (`was` is Koha's state before) or added (`was` is `new`).
    Issue {
        number: usize,
        of: String,
        was: String,
        status: i64,
        serialseq: String,
        planned: Option<Date>,
        published: Option<Date>,
    },
    /// "Generate next", with a count of arrived issues or none (late).
    Generate {
        number: usize,
        of: String,
        arrived: Option<u8>,
    },
}

/// An issue as Koha's table has it: number, state, planned and published dates.
type KohaIssue = (String, i64, Option<Date>, Option<Date>);

/// What the oracle recorded.
#[derive(Debug, Default)]
struct Recording {
    biblionumber: String,
    /// Koha's `subscriptionid` of each subscription, by label.
    koha_ids: BTreeMap<String, String>,
    /// The card numbers of the patrons with no e-mail address.
    without_address: BTreeSet<String>,
    sql: String,
    steps: Vec<Step>,
    /// The issues Koha alerted at each step, in order, each with the card numbers of the
    /// patrons it e-mailed.
    alerts: BTreeMap<usize, Vec<(String, BTreeSet<String>)>>,
    /// Each subscription's issues after each step.
    issues: BTreeMap<(usize, String), Vec<KohaIssue>>,
}

fn day(text: &str) -> Option<Date> {
    (!text.is_empty()).then(|| text.parse().unwrap())
}

fn recording() -> Recording {
    let mut recording = Recording::default();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let owned = |index: usize| fields.get(index).copied().unwrap_or_default().to_owned();
        let step = || -> usize { fields[1].parse().unwrap() };
        match fields[0] {
            "biblionumber" => recording.biblionumber = owned(1),
            "subscription" => {
                recording.koha_ids.insert(owned(1), owned(2));
            }
            "patron" => {
                if fields[3] == "no-email" {
                    recording.without_address.insert(owned(1));
                }
            }
            "sql" => {
                recording.sql.push_str(fields[1]);
                recording.sql.push('\n');
            }
            "step" => recording.steps.push(Step::Issue {
                number: step(),
                of: owned(2),
                was: owned(3),
                status: fields[4].parse().unwrap(),
                serialseq: owned(5),
                planned: day(&owned(6)),
                published: day(&owned(7)),
            }),
            "generate" => recording.steps.push(Step::Generate {
                number: step(),
                of: owned(2),
                arrived: day_count(&owned(3)),
            }),
            "alert" => recording
                .alerts
                .entry(step())
                .or_default()
                .push((owned(3), BTreeSet::new())),
            "mail" => {
                let alerts = recording.alerts.get_mut(&step()).unwrap();
                alerts.last_mut().unwrap().1.insert(owned(2));
            }
            "issue" => recording
                .issues
                .entry((step(), owned(2)))
                .or_default()
                .push((
                    owned(3),
                    fields[4].parse().unwrap(),
                    day(&owned(5)),
                    day(&owned(6)),
                )),
            other => panic!("unknown line {other}"),
        }
    }
    recording
}

fn day_count(text: &str) -> Option<u8> {
    (!text.is_empty()).then(|| text.parse().unwrap())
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
            data(*b"245", &[(b'a', "Revista ficticia com avisos")]),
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

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: Connection,
    ids: BTreeMap<String, SubscriptionId>,
}

/// A library with the record and everything the recording's tables hold switched:
/// Koha's branch, patron category, patrons, frequencies, patterns, both subscriptions
/// with their requests and their first expected issues.
fn library(recording: &Recording) -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let plan = plan(recording.sql.as_bytes(), date(2026, 12, 12), &TimeZone::UTC).unwrap();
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
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'receive_issues');",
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
    assert!(read.alerts_left.is_empty(), "{read:?}");
    let mut ids = BTreeMap::new();
    for subscription in subscriptions {
        let label = recording
            .koha_ids
            .iter()
            .find(|(_, koha)| **koha == subscription.koha_id.to_string())
            .map(|(label, _)| label.clone())
            .unwrap();
        let WriteOutput::Subscriptions(SubscriptionOutput::Switched {
            id, alerts_left, ..
        }) = submit(
            &store,
            WriteCommand::Subscriptions(SubscriptionCommand::MigrateKoha {
                subscription: Box::new(subscription),
                at: Timestamp::UNIX_EPOCH,
            }),
        )
        else {
            panic!("subscription {label} did not come")
        };
        assert!(alerts_left.is_empty(), "the requests of {label} came");
        ids.insert(label, id);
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
    Library {
        _dir: dir,
        store,
        db,
        ids,
    }
}

/// The issues of `id`, oldest first.
fn issues(store: &ElzevirStore, id: SubscriptionId) -> Vec<Issue> {
    let mut issues = store.issues(id).unwrap();
    issues.sort_by_key(|issue| issue.id);
    issues
}

/// An issue's number as Koha's table shows it.
fn number(issue: &Issue) -> String {
    issue
        .number
        .clone()
        .unwrap_or_else(|| format!("No. {}", issue.values[0]))
}

/// Plain names; the numbers here use none.
struct Plain;

impl CalendarNames for Plain {
    fn weekday(&self, index: u8, _short: bool) -> String {
        format!("d{index}")
    }

    fn month(&self, index: u8, _short: bool) -> String {
        format!("m{index}")
    }

    fn season(&self, index: u8, _short: bool) -> String {
        format!("s{index}")
    }
}

/// The moment the steps happen; the alerts do not depend on it.
fn at() -> Zoned {
    date(2026, 12, 12)
        .at(10, 0, 0, 0)
        .to_zoned(TimeZone::UTC)
        .unwrap()
}

fn change(store: &ElzevirStore, command: IssueCommand, step: usize) {
    SerialIssues::change(store, LIBRARIAN, command)
        .unwrap_or_else(|e| panic!("step {step}: {e:?}"));
}

/// Sends one step as Koha's page or button sent it.
fn send(library: &Library, step: &Step) {
    let store = &library.store;
    match step {
        Step::Generate {
            number,
            of,
            arrived,
        } => {
            let command = IssueCommand::Generate {
                subscription: library.ids[of],
                generate: arrived.map_or(Generate::Late, Generate::Arrived),
                skipped: 0,
                carry_notes: false,
                today: date(2026, 12, 12),
                planned_today: false,
                numbering: Box::new(Numbering {
                    names: NameTable::from_names(&Plain),
                    factory_formula: None,
                }),
                at: Some(at()),
            };
            change(store, command, *number);
        }
        Step::Issue {
            number: step,
            of,
            was,
            status,
            serialseq,
            planned,
            published,
        } => {
            let id = library.ids[of];
            let edit = IssueEdit {
                number: serialseq.clone(),
                planned: *planned,
                published: *published,
                published_on: None,
                note: None,
                state: IssueState::from_koha_code(*status).unwrap(),
            };
            let (changes, added) = if was == "new" {
                (Vec::new(), Some(edit))
            } else {
                // Koha's page finds the newest issue with the number.
                let current = issues(store, id);
                let issue = current
                    .iter()
                    .rev()
                    .find(|issue| number(issue) == *serialseq)
                    .unwrap_or_else(|| panic!("step {step}: no issue {serialseq} of {of}"));
                let change = IssueChange {
                    issue: issue.id,
                    row_version: issue.row_version,
                    action: elzevir_app::serial_issues::IssueAction::Edit(edit),
                };
                (vec![change], None)
            };
            let command = IssueCommand::Change {
                at: Some(at()),
                subscription: id,
                changes,
                skipped: 0,
                carry_notes: false,
                added,
                items: ReceivedItems {
                    blocks: Vec::new(),
                    auto_barcode: AutoBarcode::Off,
                    previous_loanable: false,
                },
            };
            change(store, command, *step);
        }
    }
}

fn label_of(step: &Step) -> (usize, &str) {
    match step {
        Step::Issue { number, of, .. } | Step::Generate { number, of, .. } => (*number, of),
    }
}

/// The alerts queued after notice `after`: by issue, in the order queued, the card numbers
/// e-mailed and those whose notice failed.
type Alerted = Vec<(String, BTreeSet<String>, BTreeSet<String>)>;

fn alerted(db: &Connection, after: i64) -> (Alerted, i64) {
    let mut statement = db
        .prepare(
            "SELECT n.id, a.issue, p.cardnumber, n.transport, n.status
             FROM notices n JOIN notice_serial_issues a ON a.notice_id = n.id
             JOIN patrons p ON p.id = n.patron_id
             WHERE n.kind = 'SERIAL_ALERT' AND n.id > ?1 ORDER BY n.id",
        )
        .unwrap();
    let rows: Vec<(i64, String, String, String, String)> = statement
        .query_map([after], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut alerted: Alerted = Vec::new();
    let mut last = after;
    for (id, issue, card, transport, status) in rows {
        last = id;
        assert_eq!(transport, "email", "the switch gives the message by e-mail");
        if alerted.last().is_none_or(|(kept, ..)| *kept != issue) {
            alerted.push((issue.clone(), BTreeSet::new(), BTreeSet::new()));
        }
        let (_, mailed, failed) = alerted.last_mut().unwrap();
        if status == "failed" {
            failed.insert(card);
        } else {
            mailed.insert(card);
        }
    }
    (alerted, last)
}

#[test]
fn the_alerts_go_to_the_patrons_koha_alerted() {
    let recording = recording();
    let library = library(&recording);
    let mut last = 0;
    let mut sent = 0;
    for step in &recording.steps {
        send(&library, step);
        let (at_step, of) = label_of(step);
        let koha_issues = &recording.issues[&(at_step, of.to_owned())];
        let ours: Vec<KohaIssue> = issues(&library.store, library.ids[of])
            .iter()
            .map(|issue| {
                (
                    number(issue),
                    i64::from(issue.state.koha_code()),
                    issue.planned,
                    issue.published,
                )
            })
            .collect();
        assert_eq!(
            &ours, koha_issues,
            "the issues of {of} after step {at_step}"
        );
        let (queued, newest) = alerted(&library.db, last);
        last = newest;
        let koha = recording.alerts.get(&at_step).cloned().unwrap_or_default();
        let ours: Vec<(String, BTreeSet<String>)> = queued
            .iter()
            .map(|(issue, mailed, _)| (issue.clone(), mailed.clone()))
            .collect();
        assert_eq!(ours, koha, "the alerts of step {at_step}");
        // Koha skips a patron with no address; Elzevir keeps a failed notice (item 28).
        for (issue, _, failed) in &queued {
            assert_eq!(
                failed, &recording.without_address,
                "the failed notices of {issue} at step {at_step}"
            );
        }
        sent += koha.len();
    }
    assert_eq!(sent, 5, "the recording alerts five issues");
}
