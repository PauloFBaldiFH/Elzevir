// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily run that marks late issues (docs/specs/serials/late-issues.md, items 1 to 7,
//! tests 1 to 5), with fictional subscriptions.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::serial_issues::{
    Issue, IssueCommand, IssueOutput, LanguageNumbering, LateNumbering, LateRun, SerialIssues,
};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::names::NameTable;
use elzevir_domain::serial::numbering::{CalendarNames, FactoryPattern};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

const LIBRARIAN: StaffId = StaffId(1);
const MONTHLY: FrequencyId = FrequencyId(7);
const IRREGULAR: FrequencyId = FrequencyId(13);
/// The factory pattern "Number", whose formula the run reads in the library's language.
const NUMBER: PatternId = PatternId(1);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: rusqlite::Connection,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions'),
                                             (1, 'receive_issues');
         INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional journal');",
    )
    .unwrap();
    Library {
        _dir: dir,
        store,
        db,
    }
}

/// A subscription whose first issue comes on 15 January 2026, with `grace_days`.
fn subscribe(library: &Library, frequency: FrequencyId, grace_days: u16) -> SubscriptionId {
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance: InstanceId(10),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency,
        pattern: NUMBER,
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    match Subscriptions::change(&library.store, LIBRARIAN, command).unwrap() {
        SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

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

fn numbering() -> Box<LateNumbering> {
    Box::new(LateNumbering {
        library: LanguageNumbering {
            names: NameTable::from_names(&Plain),
            formulas: vec![(FactoryPattern::Number, "Nº {X}".to_owned())],
        },
        languages: Vec::new(),
    })
}

/// Runs the late run on `today`, as the server does, without staff.
fn run(library: &Library, today: Date, carry_notes: bool) -> LateRun {
    let command = WriteCommand::Issues(IssueCommand::MarkLate {
        today,
        carry_notes,
        numbering: numbering(),
    });
    match library.store.submit(command).unwrap().wait().unwrap() {
        WriteOutput::Issues(IssueOutput::MarkedLate(run)) => run,
        other => panic!("expected a late run, got {other:?}"),
    }
}

fn issues(library: &Library, id: SubscriptionId) -> Vec<Issue> {
    library.store.issues(id).unwrap()
}

fn expected(library: &Library, id: SubscriptionId) -> Issue {
    issues(library, id)
        .into_iter()
        .find(|issue| issue.state == IssueState::Expected)
        .unwrap()
}

fn marked(run: &LateRun) -> Vec<SubscriptionId> {
    run.marked
        .iter()
        .map(|(subscription, _)| *subscription)
        .collect()
}

#[test]
fn issues_are_marked_from_the_last_day_of_their_grace() {
    let library = library();
    let on_time = subscribe(&library, MONTHLY, 0);
    let graced = subscribe(&library, MONTHLY, 5);
    let irregular = subscribe(&library, IRREGULAR, 0);
    let closed = subscribe(&library, MONTHLY, 0);
    let undated = subscribe(&library, MONTHLY, 0);
    let ended = subscribe(&library, MONTHLY, 0);
    library
        .db
        .execute_batch(&format!(
            "UPDATE subscriptions SET closed = 1 WHERE id = {};
             UPDATE serial_issues SET published = NULL WHERE subscription_id = {};
             UPDATE subscriptions SET end_date = '2025-12-31' WHERE id = {};",
            closed.0, undated.0, ended.0
        ))
        .unwrap();

    let first = expected(&library, on_time);
    let day = run(&library, date(2026, 1, 15), false);
    assert!(day.ran);
    assert_eq!(marked(&day), [on_time, ended]);
    assert_eq!(day.marked[0].1, first.id);
    assert!(day.failed.is_empty());
    let late = issues(&library, on_time)
        .into_iter()
        .find(|issue| issue.id == first.id)
        .unwrap();
    assert_eq!(late.state, IssueState::Late);
    let next = expected(&library, on_time);
    assert_eq!(next.planned, Some(date(2026, 2, 15)));
    assert_eq!(next.values, [2, 0, 0]);
    for untouched in [graced, irregular, closed, undated] {
        assert_eq!(
            expected(&library, untouched).planned,
            Some(date(2026, 1, 15))
        );
    }

    // The same day again marks nothing; the last day of the grace period does.
    assert_eq!(run(&library, date(2026, 1, 15), false), LateRun::default());
    let day = run(&library, date(2026, 1, 20), false);
    assert_eq!(marked(&day), [graced]);
}

#[test]
fn marking_keeps_what_staff_wrote_and_carries_the_note_only_when_asked() {
    let library = library();
    let id = subscribe(&library, MONTHLY, 0);
    let first = expected(&library, id);
    library
        .db
        .execute_batch(&format!(
            "UPDATE serial_issues SET note = 'Veio sem capa', published_on = 'janeiro de 2026'
             WHERE id = {};
             INSERT INTO subscription_history (subscription_id, received, missing)
             VALUES ({}, '', 'Nº 1; Nº 5');",
            first.id.0, id.0
        ))
        .unwrap();
    run(&library, date(2026, 1, 15), false);
    let late = issues(&library, id)
        .into_iter()
        .find(|issue| issue.id == first.id)
        .unwrap();
    assert_eq!(late.state, IssueState::Late);
    assert_eq!(late.number, None);
    assert_eq!(
        (late.planned, late.published),
        (first.planned, first.published)
    );
    assert_eq!(late.published_on.as_deref(), Some("janeiro de 2026"));
    assert_eq!(late.note.as_deref(), Some("Veio sem capa"));
    let next = expected(&library, id);
    assert_eq!(next.note, None, "notes are not carried");
    let lists = library.store.history(id).unwrap();
    assert_eq!(
        lists.missing, "Nº 5",
        "the factory number read in the library's language"
    );

    library
        .db
        .execute(
            "UPDATE serial_issues SET note = 'Pedir de novo' WHERE id = ?1",
            [next.id.0],
        )
        .unwrap();
    run(&library, date(2026, 2, 15), true);
    assert_eq!(
        expected(&library, id).note.as_deref(),
        Some("Pedir de novo"),
        "notes are carried"
    );
}

#[test]
fn a_subscription_moves_on_one_late_issue_a_day() {
    let library = library();
    let id = subscribe(&library, MONTHLY, 0);
    let day = date(2026, 3, 20);
    assert_eq!(run(&library, day, false).marked.len(), 1);
    // The new expected issue, of 15 February, is late too, and waits for tomorrow.
    assert_eq!(expected(&library, id).planned, Some(date(2026, 2, 15)));
    assert!(run(&library, day, false).marked.is_empty());
    assert_eq!(run(&library, date(2026, 3, 21), false).marked.len(), 1);
    assert_eq!(run(&library, date(2026, 3, 22), false).marked.len(), 1);
    assert_eq!(expected(&library, id).planned, Some(date(2026, 4, 15)));
    assert!(run(&library, date(2026, 3, 23), false).marked.is_empty());
}

#[test]
fn a_subscription_that_cannot_be_marked_is_counted_and_the_others_are_marked() {
    let library = library();
    let broken = subscribe(&library, MONTHLY, 0);
    let fine = subscribe(&library, MONTHLY, 0);
    library
        .db
        .execute_batch(&format!(
            "CREATE TRIGGER refuse_next BEFORE INSERT ON serial_issues
             WHEN NEW.subscription_id = {}
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            broken.0
        ))
        .unwrap();
    let before = expected(&library, broken);
    let day = run(&library, date(2026, 1, 15), false);
    assert_eq!(day.failed, [broken]);
    assert_eq!(marked(&day), [fine]);
    // Nothing of the failed subscription was written.
    assert_eq!(expected(&library, broken), before);
    assert_eq!(issues(&library, broken).len(), 1);
}

#[test]
fn the_audit_entry_keeps_the_day_and_not_the_language_packs() {
    let library = library();
    subscribe(&library, MONTHLY, 0);
    run(&library, date(2026, 1, 15), false);
    let payload: String = library
        .db
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'serial_issues.mark_late'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(payload, r#"{"today":"2026-01-15"}"#);
}
