// SPDX-License-Identifier: GPL-3.0-or-later
//! Serial subscriptions in the store (docs/specs/serials/subscriptions.md, items 13 to
//! 19).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::catalog::StatementReader;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::registries::{RegistryChange, RegistryEntry, RegistryRefusal};
use elzevir_app::serials::{
    FrequencyId, PatternId, SerialCommand, SerialRefusal, SerialRow, SerialSettings,
    SerialSettingsError,
};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    ExpectedIssueRow, SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionLanguage,
    SubscriptionOutput, SubscriptionRefusal, Subscriptions, SubscriptionsError,
};
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, PolicyId, SublocationId};
use elzevir_domain::serial::frequency::Count;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

const LIBRARIAN: StaffId = StaffId(1);
const JOURNAL: InstanceId = InstanceId(10);
const MONTHLY: FrequencyId = FrequencyId(7);
const IRREGULAR: FrequencyId = FrequencyId(13);
const NUMBER: PatternId = PatternId(1);
const VOLUME_NUMBER: PatternId = PatternId(3);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions'),
                                             (1, 'edit_subscriptions'), (1, 'delete_subscriptions'),
                                             (1, 'serial_settings');
         INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Bairro');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Periódicos'), (2, 'Empréstimo');
         INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Hemeroteca'), (2, 2, 'Sala');
         INSERT INTO collections (id, branch_id, name) VALUES (1, 1, 'Periódicos'), (2, 2, 'Geral');
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal'), (2, 'A fictional review');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional journal'),
                                                          (11, 1, 'A fictional journal online'),
                                                          (20, 2, 'A fictional review');",
    )
    .unwrap();
    (dir, store, db)
}

fn issues(count: u16) -> Length {
    Length::Issues(NonZeroU16::new(count).unwrap())
}

fn terms(first: Date) -> Terms {
    Terms {
        first_issue: first,
        start: first,
        length: Some(issues(12)),
        typed_end: None,
        grace_days: 5,
        irregular: BTreeSet::new(),
        skip_numbers: false,
        values: [1, 0, 0],
        inner: [0, 0, 0],
        call_number: Some("050 R454".to_owned()),
        note: None,
        staff_note: Some("Doação da prefeitura".to_owned()),
    }
}

fn draft() -> SubscriptionDraft {
    SubscriptionDraft {
        instance: JOURNAL,
        branch: BranchId(1),
        sublocation: Some(SublocationId(1)),
        collection: Some(CollectionId(1)),
        adds_items: true,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: MONTHLY,
        pattern: NUMBER,
        language: Some(SubscriptionLanguage::Portuguese),
        terms: terms(date(2026, 1, 15)),
        history: elzevir_app::subscriptions::HistorySettings::default(),
    }
}

fn change(
    store: &ElzevirStore,
    command: SubscriptionCommand,
) -> Result<SubscriptionOutput, SubscriptionRefusal> {
    Subscriptions::change(store, LIBRARIAN, command).map_err(|error| match error {
        SubscriptionsError::Refused(refusal) => refusal,
        other => panic!("unexpected failure: {other}"),
    })
}

fn create(
    store: &ElzevirStore,
    draft: SubscriptionDraft,
) -> Result<SubscriptionId, SubscriptionRefusal> {
    match change(
        store,
        SubscriptionCommand::Create {
            draft: Box::new(draft),
        },
    )? {
        SubscriptionOutput::Saved { id, row_version } => {
            assert_eq!(row_version, 1);
            Ok(id)
        }
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

fn edit(
    store: &ElzevirStore,
    id: SubscriptionId,
    draft: SubscriptionDraft,
    expected_on: Option<Date>,
) -> Result<i64, SubscriptionRefusal> {
    let row_version = store.subscription(id).unwrap().unwrap().row_version;
    match change(
        store,
        SubscriptionCommand::Edit {
            id,
            row_version,
            draft: Box::new(draft),
            expected_on,
        },
    )? {
        SubscriptionOutput::Saved { row_version, .. } => Ok(row_version),
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

fn delete(store: &ElzevirStore, id: SubscriptionId) -> Result<(), SubscriptionRefusal> {
    let row_version = store.subscription(id).unwrap().unwrap().row_version;
    change(store, SubscriptionCommand::Delete { id, row_version }).map(|_| ())
}

fn work_classes(store: &ElzevirStore, work: i64) -> Vec<String> {
    store
        .description(EntityRef {
            entity: EntityKind::Work,
            id: work,
        })
        .unwrap()
        .classes
}

fn version_of(db: &rusqlite::Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

/// An issue that arrived, which receiving (task 10.3) will write.
fn arrived(db: &rusqlite::Connection, id: SubscriptionId) {
    db.execute(
        "INSERT INTO serial_issues (subscription_id, status, planned, published, value_x,
             value_y, value_z)
         VALUES (?1, 'arrived', '2026-01-15', '2026-01-15', 1, 0, 0)",
        [id.0],
    )
    .unwrap();
}

#[test]
fn a_new_subscription_keeps_what_it_was_saved_with_and_expects_its_first_issue() {
    let (_dir, store, _db) = institution();
    let id = create(&store, draft()).unwrap();
    let saved = store.subscription(id).unwrap().unwrap();
    assert_eq!(saved.draft, draft());
    assert_eq!(saved.in_unit, Count::ONE);
    assert!(!saved.closed);
    // 12 monthly issues from 15 January end on 15 January of the next year (item 6).
    assert_eq!(saved.end_date, Some(date(2027, 1, 15)));
    assert_eq!(
        saved.expected,
        Some(ExpectedIssueRow {
            planned: Some(date(2026, 1, 15)),
            in_unit: Count::ONE,
            values: [1, 0, 0],
        })
    );
    assert_eq!(store.subscriptions_of(JOURNAL).unwrap(), vec![saved]);
    assert!(store.subscriptions_of(InstanceId(20)).unwrap().is_empty());
    // The catalog screen counts them per Instance and leaves out those with none
    // (history-and-alerts.md, item 9).
    assert_eq!(
        store
            .subscription_counts(&[JOURNAL, InstanceId(20)])
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        vec![(JOURNAL, 1)]
    );
}

#[test]
fn irregular_positions_and_a_typed_end_date_are_kept() {
    let (_dir, store, _db) = institution();
    let mut draft = draft();
    draft.terms.length = None;
    draft.terms.typed_end = Some(date(2026, 6, 30));
    draft.terms.irregular = [3, 7].into();
    draft.terms.skip_numbers = true;
    draft.language = None;
    draft.sublocation = None;
    draft.collection = None;
    let id = create(&store, draft.clone()).unwrap();
    let saved = store.subscription(id).unwrap().unwrap();
    assert_eq!(saved.draft, draft);
    assert_eq!(saved.end_date, Some(date(2026, 6, 30)));
}

#[test]
fn a_subscription_makes_its_work_a_serial_once_and_refreshes_its_instances() {
    let (_dir, store, db) = institution();
    let before = version_of(&db, "SELECT row_version FROM works WHERE id = 1");
    create(&store, draft()).unwrap();
    assert!(work_classes(&store, 1).contains(&"Serial".to_owned()));
    let after = version_of(&db, "SELECT row_version FROM works WHERE id = 1");
    assert_eq!(after, before + 1);
    // A second subscription to the same Work changes nothing more.
    let mut again = draft();
    again.instance = InstanceId(11);
    create(&store, again).unwrap();
    let classes = work_classes(&store, 1);
    assert_eq!(classes.iter().filter(|class| *class == "Serial").count(), 1);
    assert_eq!(
        version_of(&db, "SELECT row_version FROM works WHERE id = 1"),
        after
    );
    // The other Work is untouched.
    assert!(!work_classes(&store, 2).contains(&"Serial".to_owned()));
}

/// A change that makes a draft wrong.
type Spoil = fn(&mut SubscriptionDraft);

#[test]
fn records_that_do_not_exist_or_do_not_agree_are_refused() {
    let (_dir, store, db) = institution();
    let cases: Vec<(Spoil, SubscriptionRefusal)> = vec![
        (
            |draft| draft.instance = InstanceId(99),
            SubscriptionRefusal::UnknownInstance,
        ),
        (
            |draft| draft.branch = BranchId(9),
            SubscriptionRefusal::UnknownBranch,
        ),
        (
            |draft| draft.sublocation = Some(SublocationId(2)),
            SubscriptionRefusal::SublocationOfAnotherBranch,
        ),
        (
            |draft| draft.collection = Some(CollectionId(2)),
            SubscriptionRefusal::CollectionOfAnotherBranch,
        ),
        (
            |draft| draft.item_policy = Some(PolicyId(99)),
            SubscriptionRefusal::UnknownPolicy,
        ),
        (
            |draft| draft.previous_policy = Some(PolicyId(99)),
            SubscriptionRefusal::UnknownPreviousPolicy,
        ),
        (
            |draft| draft.frequency = FrequencyId(99),
            SubscriptionRefusal::UnknownFrequency,
        ),
        (
            |draft| draft.pattern = PatternId(99),
            SubscriptionRefusal::UnknownPattern,
        ),
        (
            |draft| {
                draft.frequency = IRREGULAR;
                draft.terms.length = Some(Length::Months(NonZeroU16::new(6).unwrap()));
            },
            SubscriptionRefusal::IrregularNeedsIssues,
        ),
    ];
    for (spoil, refusal) in cases {
        let mut draft = draft();
        spoil(&mut draft);
        assert_eq!(create(&store, draft), Err(refusal));
    }
    assert_eq!(version_of(&db, "SELECT count(*) FROM subscriptions"), 0);
    assert_eq!(version_of(&db, "SELECT count(*) FROM serial_issues"), 0);
    assert!(!work_classes(&store, 1).contains(&"Serial".to_owned()));
}

#[test]
fn an_irregular_frequency_counts_its_length_in_issues() {
    let (_dir, store, _db) = institution();
    let mut draft = draft();
    draft.frequency = IRREGULAR;
    let id = create(&store, draft).unwrap();
    let saved = store.subscription(id).unwrap().unwrap();
    // Koha's `_guess_enddate` gives none for an irregular frequency (item 6).
    assert_eq!(saved.end_date, None);
    assert_eq!(
        saved.expected.map(|issue| issue.planned),
        Some(Some(date(2026, 1, 15)))
    );
}

#[test]
fn a_retired_frequency_or_pattern_is_refused_for_new_subscriptions_but_kept_by_old_ones() {
    let (_dir, store, db) = institution();
    let id = create(&store, draft()).unwrap();
    db.execute_batch(
        "UPDATE serial_frequencies SET state = 'retired' WHERE id = 7;
         UPDATE serial_patterns SET state = 'retired' WHERE id = 1;",
    )
    .unwrap();
    assert_eq!(
        create(&store, draft()),
        Err(SubscriptionRefusal::RetiredFrequency)
    );
    let mut other_frequency = draft();
    other_frequency.frequency = FrequencyId(4);
    assert_eq!(
        create(&store, other_frequency),
        Err(SubscriptionRefusal::RetiredPattern)
    );
    // The old subscription keeps both through an edit.
    let mut kept = draft();
    kept.terms.grace_days = 10;
    assert_eq!(edit(&store, id, kept, None), Ok(2));
    // But it cannot move to a retired row it did not have.
    db.execute(
        "UPDATE serial_patterns SET state = 'retired' WHERE id = 3",
        [],
    )
    .unwrap();
    let mut moved = draft();
    moved.pattern = VOLUME_NUMBER;
    assert_eq!(
        edit(&store, id, moved, None),
        Err(SubscriptionRefusal::RetiredPattern)
    );
}

#[test]
fn while_no_issue_arrived_an_edit_makes_the_first_expected_issue_again() {
    let (_dir, store, _db) = institution();
    let id = create(&store, draft()).unwrap();
    let mut changed = draft();
    changed.terms.values = [5, 0, 0];
    changed.terms.first_issue = date(2026, 2, 1);
    assert_eq!(edit(&store, id, changed.clone(), None), Ok(2));
    let saved = store.subscription(id).unwrap().unwrap();
    assert_eq!(saved.draft, changed);
    assert_eq!(
        saved.expected,
        Some(ExpectedIssueRow {
            planned: Some(date(2026, 2, 1)),
            in_unit: Count::ONE,
            values: [5, 0, 0],
        })
    );
    // A new date for the expected issue becomes the first issue's date.
    assert_eq!(edit(&store, id, changed, Some(date(2026, 3, 10))), Ok(3));
    let saved = store.subscription(id).unwrap().unwrap();
    assert_eq!(saved.draft.terms.first_issue, date(2026, 3, 10));
    assert_eq!(
        saved.expected.and_then(|issue| issue.planned),
        Some(date(2026, 3, 10))
    );
}

#[test]
fn after_an_issue_arrived_an_edit_only_moves_the_expected_issue() {
    let (_dir, store, db) = institution();
    let id = create(&store, draft()).unwrap();
    arrived(&db, id);
    let mut changed = draft();
    changed.terms.staff_note = None;
    assert_eq!(
        edit(&store, id, changed.clone(), Some(date(2026, 2, 20))),
        Ok(2)
    );
    let saved = store.subscription(id).unwrap().unwrap();
    assert_eq!(saved.draft.terms.staff_note, None);
    assert_eq!(saved.draft.terms.first_issue, date(2026, 1, 15));
    assert_eq!(
        saved.expected,
        Some(ExpectedIssueRow {
            planned: Some(date(2026, 2, 20)),
            in_unit: Count::ONE,
            values: [1, 0, 0],
        })
    );
}

#[test]
fn an_edit_or_delete_of_an_old_version_or_an_unknown_subscription_is_refused() {
    let (_dir, store, _db) = institution();
    let id = create(&store, draft()).unwrap();
    edit(&store, id, draft(), None).unwrap();
    let stale = SubscriptionCommand::Edit {
        id,
        row_version: 1,
        draft: Box::new(draft()),
        expected_on: None,
    };
    assert_eq!(change(&store, stale), Err(SubscriptionRefusal::Stale));
    assert_eq!(
        change(&store, SubscriptionCommand::Delete { id, row_version: 1 }),
        Err(SubscriptionRefusal::Stale)
    );
    let unknown = SubscriptionId(99);
    assert_eq!(
        change(
            &store,
            SubscriptionCommand::Delete {
                id: unknown,
                row_version: 1
            }
        ),
        Err(SubscriptionRefusal::Unknown)
    );
}

#[test]
fn a_subscription_without_handled_issues_is_deleted_with_its_expected_issue() {
    let (_dir, store, db) = institution();
    let mut draft = draft();
    draft.terms.irregular = [2].into();
    let id = create(&store, draft).unwrap();
    delete(&store, id).unwrap();
    assert_eq!(store.subscription(id).unwrap(), None);
    assert_eq!(version_of(&db, "SELECT count(*) FROM serial_issues"), 0);
    assert_eq!(
        version_of(&db, "SELECT count(*) FROM subscription_irregular"),
        0
    );
}

#[test]
fn a_subscription_with_handled_issues_cannot_be_deleted() {
    let (_dir, store, db) = institution();
    let id = create(&store, draft()).unwrap();
    arrived(&db, id);
    arrived(&db, id);
    assert_eq!(
        delete(&store, id),
        Err(SubscriptionRefusal::HasIssues { issues: 2 })
    );
    assert!(store.subscription(id).unwrap().is_some());
}

#[test]
fn a_frequency_or_pattern_in_use_cannot_be_deleted() {
    let (_dir, store, _db) = institution();
    create(&store, draft()).unwrap();
    let mut second = draft();
    second.instance = InstanceId(20);
    create(&store, second).unwrap();
    for row in [SerialRow::Frequency(MONTHLY), SerialRow::Pattern(NUMBER)] {
        let refused = SerialSettings::change(&store, LIBRARIAN, SerialCommand::Delete { row });
        assert_eq!(
            refused,
            Err(SerialSettingsError::Refused(SerialRefusal::InUse {
                subscriptions: 2
            }))
        );
    }
    // A row nobody uses still goes.
    SerialSettings::change(
        &store,
        LIBRARIAN,
        SerialCommand::Delete {
            row: SerialRow::Frequency(IRREGULAR),
        },
    )
    .unwrap();
}

#[test]
fn the_policies_of_new_items_and_previous_issues_are_kept_and_in_use() {
    let (_dir, store, db) = institution();
    let mut with_policies = draft();
    with_policies.item_policy = Some(PolicyId(1));
    with_policies.previous_policy = Some(PolicyId(2));
    let id = create(&store, with_policies.clone()).unwrap();
    assert_eq!(
        store.subscription(id).unwrap().unwrap().draft,
        with_policies
    );
    let delete_policy = |policy| {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
                RegistryChange::Delete(RegistryEntry::Policy(policy)),
            )))
            .unwrap()
            .wait()
    };
    for policy in [PolicyId(1), PolicyId(2)] {
        assert!(
            matches!(
                delete_policy(policy),
                Err(CommandFailed::Rejected(WriteRefusal::Catalog(
                    elzevir_app::catalog::CatalogRefusal::Registry(RegistryRefusal::InUse)
                )))
            ),
            "a subscription uses policy {policy:?}"
        );
    }
    let mut only_previous = with_policies;
    only_previous.item_policy = None;
    edit(&store, id, only_previous.clone(), None).unwrap();
    assert_eq!(
        store.subscription(id).unwrap().unwrap().draft,
        only_previous
    );
    assert!(matches!(
        delete_policy(PolicyId(1)),
        Ok(WriteOutput::Catalog(_))
    ));
    let mut without = only_previous;
    without.previous_policy = None;
    edit(&store, id, without, None).unwrap();
    assert_eq!(
        version_of(&db, "SELECT count(*) FROM subscription_policies"),
        0,
        "a subscription without policies has no row"
    );
    delete(&store, id).unwrap();
}

#[test]
fn the_index_orders_a_subscription_without_the_initial_article() {
    use elzevir_app::subscription_search::SubscriptionSource;

    let (_dir, store, db) = institution();
    let id = create(&store, draft()).unwrap();
    let key = || {
        let documents = store.documents(&[id], &[]).unwrap();
        documents.first().unwrap().title_key.clone()
    };
    // Nobody said the language: "a" may be a word (title-order.md, item 5).
    assert_eq!(key(), "a fictional journal");
    db.execute_batch(
        "INSERT INTO terms (vocabulary, code, label) VALUES (1, 'eng', 'eng') ON CONFLICT DO NOTHING;
         INSERT INTO work_languages (work_id, position, language)
         SELECT 1, 0, id FROM terms WHERE vocabulary = 1 AND code = 'eng';",
    )
    .unwrap();
    assert_eq!(key(), "fictional journal");
}
