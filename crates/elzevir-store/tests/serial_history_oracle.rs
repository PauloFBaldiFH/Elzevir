// SPDX-License-Identifier: GPL-3.0-or-later
//! The collection history and the issue views of two subscriptions, recorded on the Koha
//! oracle with `tools/koha-parity/serials_history.pl`
//! (docs/specs/serials/history-and-alerts.md, item 16): Koha's subscriptions, one that
//! keeps its history by itself and one kept by hand, come through the switch with their
//! first expected issue; each step of Koha's receiving page and history form is sent as
//! the same change here. The lists after each step, the history at the end, the latest
//! issues at three counts and the OPAC's issues by year must be Koha's.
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
use elzevir_app::serial_issues::{
    Issue, IssueAction, IssueChange, IssueCommand, IssueOutput, SerialIssues,
};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::serials::SerialCommand;
use elzevir_app::staff::StaffId;
use elzevir_app::subscription_views::{issues_by_year, latest_issues};
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::serial::history::{HistoryForm, IssueCount};
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use rusqlite::Connection;

const RECORDING: &str = include_str!("data/koha-serial-history-oracle.tsv");
const LIBRARIAN: StaffId = StaffId(1);

/// The tables a Koha dump needs besides the recorded ones: one fictional patron, as a
/// dump without patrons is refused, and the fictional branch.
const PREFIX: &str = "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `branches` (`branchcode` text, `branchname` text);
INSERT INTO `branches` VALUES ('FIC','Biblioteca Ficticia');
";

/// One submission of Koha's receiving page or history form.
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
    /// The history form: start, end, received, missing, public note, staff note.
    History {
        number: usize,
        of: String,
        form: HistoryForm,
    },
}

/// What the oracle recorded.
#[derive(Debug, Default)]
struct Recording {
    biblionumber: String,
    /// Koha's `subscriptionid` of each subscription, by label.
    koha_ids: BTreeMap<String, String>,
    sql: String,
    steps: Vec<Step>,
    /// The received and missing lists after each step.
    lists: Vec<(String, String)>,
    /// Each history at the end, by label: start, end, received, missing, public note,
    /// staff note.
    histories: BTreeMap<String, [String; 6]>,
    /// `GetLatestSerials` by label and count: number and state, in order.
    latest: BTreeMap<(String, u8), Vec<(String, i64)>>,
    /// `PrepareSerialsData`: year, label, number and state, in order.
    years: Vec<(String, String, String, i64)>,
}

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn day(text: &str) -> Option<Date> {
    some(text).map(|text| text.parse().unwrap())
}

fn recording() -> Recording {
    let mut recording = Recording::default();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let owned = |index: usize| fields.get(index).copied().unwrap_or_default().to_owned();
        match fields[0] {
            "biblionumber" => recording.biblionumber = owned(1),
            "subscription" => {
                recording.koha_ids.insert(owned(1), owned(2));
            }
            "sql" => {
                recording.sql.push_str(fields[1]);
                recording.sql.push('\n');
            }
            "step" => recording.steps.push(Step::Issue {
                number: fields[1].parse().unwrap(),
                of: owned(2),
                was: owned(3),
                status: fields[4].parse().unwrap(),
                serialseq: owned(5),
                planned: day(&owned(6)),
                published: day(&owned(7)),
            }),
            "history-edit" => recording.steps.push(Step::History {
                number: fields[1].parse().unwrap(),
                of: owned(2),
                form: HistoryForm {
                    start: day(&owned(3)),
                    end: day(&owned(4)),
                    received: owned(5),
                    missing: owned(6),
                    public_note: owned(7),
                    staff_note: owned(8),
                },
            }),
            "lists" => recording.lists.push((owned(3), owned(4))),
            "history" => {
                let values = [2, 3, 4, 5, 6, 7].map(owned);
                recording.histories.insert(owned(1), values);
            }
            "latest" => recording
                .latest
                .entry((owned(1), fields[2].parse().unwrap()))
                .or_default()
                .push((owned(4), fields[5].parse().unwrap())),
            "year" => {
                recording
                    .years
                    .push((owned(1), owned(2), owned(3), fields[4].parse().unwrap()));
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
            data(*b"245", &[(b'a', "Revista ficticia com historico")]),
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

/// A library with the record, Koha's branch, frequencies and patterns, and both
/// subscriptions and their first expected issues switched; their Elzevir numbers by
/// label.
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
        date(2026, 12, 12),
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
    let mut ids = BTreeMap::new();
    for subscription in subscriptions {
        let label = recording
            .koha_ids
            .iter()
            .find(|(_, koha)| **koha == subscription.koha_id.to_string())
            .map(|(label, _)| label.clone())
            .unwrap();
        let WriteOutput::Subscriptions(SubscriptionOutput::Switched { id, .. }) = submit(
            &store,
            WriteCommand::Subscriptions(SubscriptionCommand::MigrateKoha {
                subscription: Box::new(subscription),
                at: jiff::Timestamp::UNIX_EPOCH,
            }),
        ) else {
            panic!("subscription {label} did not come")
        };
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
    (dir, store, ids)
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

fn no_items() -> ReceivedItems {
    ReceivedItems {
        blocks: Vec::new(),
        auto_barcode: AutoBarcode::Off,
        previous_loanable: false,
    }
}

/// Sends one step as Koha's page or form sent it.
fn send(store: &ElzevirStore, ids: &BTreeMap<String, SubscriptionId>, step: &Step) {
    match step {
        Step::History { of, form, .. } => {
            submit(
                store,
                WriteCommand::Subscriptions(SubscriptionCommand::EditHistory {
                    id: ids[of],
                    form: Box::new(form.clone()),
                    read: None,
                }),
            );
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
            let id = ids[of];
            let edit = IssueEdit {
                number: serialseq.clone(),
                planned: *planned,
                published: *published,
                published_on: None,
                note: None,
                state: IssueState::from_koha_code(*status).unwrap_or(IssueState::Expected),
            };
            let (changes, added) = if was == "new" {
                (Vec::new(), Some(edit))
            } else {
                let current = issues(store, id);
                // Koha's page finds the newest issue with the number.
                let issue = current
                    .iter()
                    .rev()
                    .find(|issue| number(issue) == *serialseq)
                    .unwrap_or_else(|| panic!("step {step}: no issue {serialseq} of {of}"));
                let action = if *status == 6 {
                    IssueAction::Delete {
                        number: serialseq.clone(),
                        published: *published,
                        note: None,
                    }
                } else {
                    IssueAction::Edit(edit)
                };
                let change = IssueChange {
                    issue: issue.id,
                    row_version: issue.row_version,
                    action,
                };
                (vec![change], None)
            };
            let command = IssueCommand::Change {
                at: None,
                subscription: id,
                changes,
                skipped: 0,
                carry_notes: true,
                added,
                items: no_items(),
            };
            SerialIssues::change(store, LIBRARIAN, command)
                .unwrap_or_else(|e| panic!("step {step}: {e:?}"));
        }
    }
}

fn label_of(step: &Step) -> (usize, &str) {
    match step {
        Step::Issue { number, of, .. } | Step::History { number, of, .. } => (*number, of),
    }
}

#[test]
fn the_history_and_the_issue_views_end_as_koha_s() {
    let recording = recording();
    let (_dir, store, ids) = library(&recording);
    for (step, (received, missing)) in recording.steps.iter().zip(&recording.lists) {
        send(&store, &ids, step);
        let (number, of) = label_of(step);
        let lists = store.history(ids[of]).unwrap();
        assert_eq!(
            (lists.received.as_str(), lists.missing.as_str()),
            (received.as_str(), missing.as_str()),
            "the lists of {of} after step {number}"
        );
    }
    for (label, koha) in &recording.histories {
        let history = store.subscription_history(ids[label]).unwrap().unwrap();
        let text = |day: Option<Date>| day.map(|day| day.to_string()).unwrap_or_default();
        let ours = [
            text(history.start),
            text(history.end),
            history.lists.received,
            history.lists.missing,
            history.public_note.unwrap_or_default(),
            history.staff_note.unwrap_or_default(),
        ];
        assert_eq!(&ours, koha, "the history of {label}");
    }
    let all: BTreeMap<&String, Vec<Issue>> = ids
        .iter()
        .map(|(label, id)| (label, issues(&store, *id)))
        .collect();
    for ((label, count), koha) in &recording.latest {
        let shown: Vec<(String, i64)> =
            latest_issues(&all[label], IssueCount::new(*count).unwrap())
                .into_iter()
                .map(|issue| (number(issue), i64::from(issue.state.koha_code())))
                .collect();
        assert_eq!(&shown, koha, "the latest {count} issues of {label}");
    }
    let label_by_id: BTreeMap<SubscriptionId, &String> =
        ids.iter().map(|(label, id)| (*id, label)).collect();
    let subscriptions: Vec<(SubscriptionId, &[Issue])> = ids
        .iter()
        .map(|(label, id)| (*id, all[label].as_slice()))
        .collect();
    let ours: Vec<(String, String, String, i64)> = issues_by_year(&subscriptions)
        .into_iter()
        .flat_map(|year| {
            let label_by_id = &label_by_id;
            year.issues.into_iter().map(move |(id, issue)| {
                (
                    year.year.to_string(),
                    label_by_id[&id].clone(),
                    number(issue),
                    i64::from(issue.state.koha_code()),
                )
            })
        })
        .collect();
    // The OPAC drops Koha's `manage` group of issues without a date (item 11).
    let koha: Vec<(String, String, String, i64)> = recording
        .years
        .iter()
        .filter(|(year, ..)| year != "manage")
        .cloned()
        .collect();
    assert!(
        recording.years.len() > koha.len(),
        "the recording has undated issues"
    );
    assert_eq!(ours, koha);
}
