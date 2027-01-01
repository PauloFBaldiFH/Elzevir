// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's history and history settings in the store
//! (docs/specs/serials/history-and-alerts.md, items 1 to 5 and 7).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::read_mark::ReadMark;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    HistorySettings, SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput,
    SubscriptionRefusal, Subscriptions, SubscriptionsError, history_mark,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::history::{HistoryForm, HistoryRefusal};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const EDITOR: StaffId = StaffId(1);
const RECEIVER: StaffId = StaffId(2);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash)
                 VALUES (1, 'ana', 'fixture'), (2, 'rui', 'fixture');
             INSERT INTO staff_permissions VALUES (1, 'staff_interface'),
                 (1, 'create_subscriptions'), (1, 'edit_subscriptions'), (2, 'staff_interface'),
                 (2, 'receive_issues');
             INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO works (id, title) VALUES (1, 'A fictional journal');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional journal');",
        )
        .unwrap();
    Library { _dir: dir, store }
}

fn draft(history: HistorySettings) -> SubscriptionDraft {
    let first = date(2026, 1, 15);
    SubscriptionDraft {
        instance: InstanceId(10),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: FrequencyId(7),
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: first,
            start: date(2026, 1, 1),
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history,
    }
}

fn create(
    library: &Library,
    history: HistorySettings,
) -> Result<SubscriptionId, SubscriptionRefusal> {
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft(history)),
    };
    match Subscriptions::change(&library.store, EDITOR, command) {
        Ok(SubscriptionOutput::Saved { id, .. }) => Ok(id),
        Ok(other) => panic!("expected a saved subscription, got {other:?}"),
        Err(SubscriptionsError::Refused(refusal)) => Err(refusal),
        Err(other) => panic!("unexpected failure: {other}"),
    }
}

fn form() -> HistoryForm {
    HistoryForm {
        start: Some(date(2020, 3, 1)),
        end: Some(date(2025, 12, 31)),
        received: "; v.1; v.2".to_owned(),
        missing: "v.3".to_owned(),
        staff_note: "Doação da biblioteca fictícia".to_owned(),
        public_note: "; Coleção de 2020 a 2025".to_owned(),
    }
}

fn edit(
    library: &Library,
    actor: StaffId,
    id: SubscriptionId,
    form: HistoryForm,
) -> Result<SubscriptionOutput, SubscriptionsError> {
    let command = SubscriptionCommand::EditHistory {
        id,
        form: Box::new(form),
        read: None,
    };
    Subscriptions::change(&library.store, actor, command)
}

#[test]
fn a_new_subscription_reads_an_empty_history_from_its_start_date() {
    let library = library();
    let id = create(&library, HistorySettings::default()).unwrap();
    let history = library.store.subscription_history(id).unwrap().unwrap();
    assert_eq!(history.start, Some(date(2026, 1, 1)));
    assert_eq!(history.end, None);
    assert!(history.lists.received.is_empty() && history.lists.missing.is_empty());
    assert_eq!((history.staff_note, history.public_note), (None, None));
    assert_eq!(
        library
            .store
            .subscription_history(SubscriptionId(99))
            .unwrap(),
        None
    );
}

/// Two people open the form, and the second to save does not undo what the first did.
#[test]
fn a_history_changed_since_it_was_read_is_not_written_over() {
    let library = library();
    let id = create(&library, HistorySettings::default()).unwrap();
    let stored = || library.store.subscription_history(id).unwrap().unwrap();
    let save = |form: HistoryForm, read: &ReadMark| {
        let command = SubscriptionCommand::EditHistory {
            id,
            form: Box::new(form),
            read: Some(read.clone()),
        };
        Subscriptions::change(&library.store, EDITOR, command)
    };
    let opened = history_mark(&stored());
    save(form(), &opened).unwrap();
    let kept = stored();
    let other = HistoryForm {
        public_note: "Só na estante fictícia".to_owned(),
        ..form()
    };
    assert_eq!(
        save(other.clone(), &opened),
        Err(SubscriptionsError::Refused(
            SubscriptionRefusal::HistoryStale
        ))
    );
    assert_eq!(stored(), kept);
    save(other, &history_mark(&kept)).unwrap();
    assert_ne!(stored(), kept);
}

#[test]
fn staff_who_edit_subscriptions_replace_the_history() {
    let library = library();
    let id = create(&library, HistorySettings::default()).unwrap();
    assert_eq!(
        edit(&library, EDITOR, id, form()),
        Ok(SubscriptionOutput::HistorySaved)
    );
    let history = library.store.subscription_history(id).unwrap().unwrap();
    assert_eq!(history.start, Some(date(2020, 3, 1)));
    assert_eq!(history.end, Some(date(2025, 12, 31)));
    assert_eq!(history.lists.received, "v.1; v.2");
    assert_eq!(history.lists.missing, "v.3");
    assert_eq!(
        history.staff_note.as_deref(),
        Some("Doação da biblioteca fictícia")
    );
    assert_eq!(
        history.public_note.as_deref(),
        Some("Coleção de 2020 a 2025")
    );
}

#[test]
fn a_history_against_its_rules_or_without_permission_is_refused() {
    let library = library();
    let id = create(&library, HistorySettings::default()).unwrap();
    let backwards = HistoryForm {
        end: Some(date(2019, 1, 1)),
        ..form()
    };
    assert_eq!(
        edit(&library, EDITOR, id, backwards),
        Err(SubscriptionsError::Refused(SubscriptionRefusal::History(
            HistoryRefusal::EndBeforeStart
        )))
    );
    assert_eq!(
        edit(&library, EDITOR, SubscriptionId(99), form()),
        Err(SubscriptionsError::Refused(SubscriptionRefusal::Unknown))
    );
    // Receiving issues is not enough (Koha: `serials.edit_subscription`).
    assert!(matches!(
        edit(&library, RECEIVER, id, form()),
        Err(SubscriptionsError::Unavailable(_))
    ));
    let history = library.store.subscription_history(id).unwrap().unwrap();
    assert!(history.lists.received.is_empty());
}

#[test]
fn the_history_settings_are_kept_and_their_counts_checked() {
    let library = library();
    let settings = HistorySettings {
        manual: true,
        staff_count: Some(5),
        opac_count: Some(100),
        offers_alerts: true,
    };
    let id = create(&library, settings).unwrap();
    let stored = library.store.subscription(id).unwrap().unwrap();
    assert_eq!(stored.draft.history, settings);
    for count in [0, 101] {
        let refused = create(
            &library,
            HistorySettings {
                opac_count: Some(count),
                ..settings
            },
        );
        assert_eq!(refused, Err(SubscriptionRefusal::BadIssueCount));
    }
}
