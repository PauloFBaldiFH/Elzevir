// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving a subscription's issues in the store (docs/specs/serials/receiving.md, items
//! 4 to 12 and 17).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::serial_issues::{
    Generate, Issue, IssueAction, IssueChange, IssueCommand, IssueId, IssueOutput, IssueRead,
    IssueReasons, IssueRefusal, IssuesError, SerialIssues,
};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::names::{NameTable, Numbering};
use elzevir_domain::serial::numbering::CalendarNames;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::{ChangeRefusal, IssueEdit, IssueState, Missing};
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

const LIBRARIAN: StaffId = StaffId(1);
const MONTHLY: FrequencyId = FrequencyId(7);
const IRREGULAR: FrequencyId = FrequencyId(13);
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

fn subscribe(library: &Library, frequency: FrequencyId) -> SubscriptionId {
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
            grace_days: 0,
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

fn edit(number: &str, published: Option<Date>, state: IssueState) -> IssueEdit {
    IssueEdit {
        number: number.to_owned(),
        planned: published,
        published,
        published_on: None,
        note: None,
        state,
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

fn issue(library: &Library, id: SubscriptionId, issue: IssueId) -> Issue {
    issues(library, id)
        .into_iter()
        .find(|found| found.id == issue)
        .unwrap()
}

fn send(library: &Library, command: IssueCommand) -> Result<IssueOutput, IssueRefusal> {
    SerialIssues::change(&library.store, LIBRARIAN, command).map_err(|error| match error {
        IssuesError::Refused(refusal) => refusal,
        other => panic!("unexpected failure: {other}"),
    })
}

fn change_one(
    library: &Library,
    id: SubscriptionId,
    target: &Issue,
    edit: IssueEdit,
    skipped: u8,
) -> Result<Option<IssueId>, IssueRefusal> {
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![IssueChange {
            issue: target.id,
            row_version: target.row_version,
            action: IssueAction::Edit(edit),
        }],
        skipped,
        carry_notes: true,
        added: None,
        items: ReceivedItems::default(),
    };
    match send(library, command)? {
        IssueOutput::Changed { next, .. } => Ok(next),
        other => panic!("expected a change, got {other:?}"),
    }
}

/// Receives the expected issue as `number`, published on its planned date.
fn receive(library: &Library, id: SubscriptionId, number: &str) -> IssueId {
    let current = expected(library, id);
    change_one(
        library,
        id,
        &current,
        edit(number, current.planned, IssueState::Arrived),
        0,
    )
    .unwrap()
    .unwrap()
}

fn lists(library: &Library, id: SubscriptionId) -> (String, String) {
    let lists = library.store.history(id).unwrap();
    (lists.received, lists.missing)
}

#[test]
fn receiving_the_expected_issue_predicts_the_next_and_lists_the_number() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let first = expected(&library, id);
    assert_eq!(first.planned, Some(date(2026, 1, 15)));
    assert_eq!(first.number, None);
    let mut arrived = edit("No. 1", Some(date(2026, 1, 16)), IssueState::Arrived);
    arrived.note = Some("Capa rasgada".to_owned());
    arrived.published_on = Some("janeiro de 2026".to_owned());
    let next = change_one(&library, id, &first, arrived, 0)
        .unwrap()
        .unwrap();

    let received = issue(&library, id, first.id);
    assert_eq!(received.state, IssueState::Arrived);
    assert_eq!(received.number.as_deref(), Some("No. 1"));
    assert_eq!(received.published, Some(date(2026, 1, 16)));
    assert_eq!(received.published_on.as_deref(), Some("janeiro de 2026"));
    assert_eq!(received.row_version, first.row_version + 1);
    // Item 8: dated from the new published date, numbered from the counters, and with the
    // changed issue's note when notes are carried over.
    let following = expected(&library, id);
    assert_eq!(following.id, next);
    assert_eq!(following.planned, Some(date(2026, 2, 16)));
    assert_eq!(following.published, Some(date(2026, 2, 16)));
    assert_eq!(following.values, [2, 0, 0]);
    assert_eq!(following.number, None);
    assert_eq!(following.note.as_deref(), Some("Capa rasgada"));
    let subscription = library.store.subscription(id).unwrap().unwrap();
    assert_eq!(subscription.draft.terms.values, [2, 0, 0]);
    // The counters moved, so a subscription form read before is stale.
    assert_eq!(subscription.row_version, 2);
    assert_eq!(lists(&library, id), ("No. 1".to_owned(), String::new()));
}

#[test]
fn notes_stay_behind_unless_carried_and_skipped_issues_move_only_the_numbers() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let first = expected(&library, id);
    let mut arrived = edit("No. 1", first.planned, IssueState::Arrived);
    arrived.note = Some("Atrasou".to_owned());
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![IssueChange {
            issue: first.id,
            row_version: first.row_version,
            action: IssueAction::Edit(arrived),
        }],
        skipped: 2,
        carry_notes: false,
        added: None,
        items: ReceivedItems::default(),
    };
    send(&library, command).unwrap();
    let following = expected(&library, id);
    assert_eq!(following.note, None);
    // Item 10: three steps for the numbers, one for the date.
    assert_eq!(following.values, [4, 0, 0]);
    assert_eq!(following.planned, Some(date(2026, 2, 15)));
}

#[test]
fn missing_numbers_leave_the_missing_list_when_they_arrive() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let first = expected(&library, id);
    let lost = IssueState::Missing(Missing::Lost);
    change_one(&library, id, &first, edit("No. 1", first.planned, lost), 0).unwrap();
    assert_eq!(lists(&library, id), (String::new(), "No. 1".to_owned()));
    let second = expected(&library, id);
    let not_issued = edit("No. 2", second.planned, IssueState::NotIssued);
    change_one(&library, id, &second, not_issued, 0).unwrap();
    assert_eq!(
        lists(&library, id),
        (String::new(), "No. 1; not issued No. 2".to_owned())
    );
    // A missing issue that turns up later is received, and no new issue is expected.
    let missing = issue(&library, id, first.id);
    let found = edit("No. 1", first.planned, IssueState::Arrived);
    assert_eq!(change_one(&library, id, &missing, found, 0), Ok(None));
    assert_eq!(
        lists(&library, id),
        ("No. 1".to_owned(), "not issued No. 2".to_owned())
    );
    assert_eq!(issues(&library, id).len(), 3);
}

#[test]
fn issues_of_one_change_are_applied_in_the_order_listed() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    receive(&library, id, "No. 1");
    let second = expected(&library, id);
    let first = issues(&library, id)
        .into_iter()
        .find(|issue| issue.state == IssueState::Arrived)
        .unwrap();
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![
            IssueChange {
                issue: second.id,
                row_version: second.row_version,
                action: IssueAction::Edit(edit("No. 2", second.planned, IssueState::Arrived)),
            },
            IssueChange {
                issue: first.id,
                row_version: first.row_version,
                action: IssueAction::Edit(edit("No. 1", first.planned, IssueState::Bound)),
            },
        ],
        skipped: 0,
        carry_notes: true,
        added: None,
        items: ReceivedItems::default(),
    };
    send(&library, command).unwrap();
    // Leaving "arrived" keeps the number on the received list, as Koha does (item 9.1).
    assert_eq!(lists(&library, id).0, "No. 1; No. 2");
    assert_eq!(issue(&library, id, first.id).state, IssueState::Bound);
    assert_eq!(expected(&library, id).values, [3, 0, 0]);
}

#[test]
fn an_irregular_frequency_receives_without_dates_and_predicts_none() {
    let library = library();
    let id = subscribe(&library, IRREGULAR);
    let first = expected(&library, id);
    change_one(
        &library,
        id,
        &first,
        edit("No. 1", None, IssueState::Arrived),
        0,
    )
    .unwrap();
    let following = expected(&library, id);
    assert_eq!(following.planned, None);
    assert_eq!(following.values, [2, 0, 0]);
}

#[test]
fn a_change_is_refused_whole_with_every_reason() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    receive(&library, id, "No. 1");
    let arrived = issues(&library, id)
        .into_iter()
        .find(|issue| issue.state == IssueState::Arrived)
        .unwrap();
    let current = expected(&library, id);
    let mut bad = edit(" ", None, IssueState::Bound);
    bad.note = Some("n".repeat(2001));
    let mut long = edit("No. 1", arrived.published, IssueState::Arrived);
    long.published_on = Some("p".repeat(256));
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![
            IssueChange {
                issue: arrived.id,
                row_version: arrived.row_version,
                action: IssueAction::Edit(long),
            },
            IssueChange {
                issue: current.id,
                row_version: current.row_version,
                action: IssueAction::Edit(bad),
            },
        ],
        skipped: 0,
        carry_notes: true,
        added: None,
        items: ReceivedItems::default(),
    };
    assert_eq!(
        send(&library, command),
        Err(IssueRefusal::Invalid(vec![
            IssueReasons {
                issue: Some(arrived.id),
                reasons: vec![ChangeRefusal::PublishedOnTooLong],
            },
            IssueReasons {
                issue: Some(current.id),
                reasons: vec![
                    ChangeRefusal::BadNumber,
                    ChangeRefusal::NoteTooLong,
                    ChangeRefusal::StateNotOffered,
                    ChangeRefusal::NoPublishedDate,
                ],
            },
        ]))
    );
    // Nothing of the change was written.
    assert_eq!(issue(&library, id, arrived.id), arrived);
    assert_eq!(expected(&library, id), current);
}

#[test]
fn unknown_stale_repeated_and_second_expected_issues_are_refused() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let other = subscribe(&library, MONTHLY);
    receive(&library, id, "No. 1");
    let arrived = issues(&library, id)
        .into_iter()
        .find(|issue| issue.state == IssueState::Arrived)
        .unwrap();
    let current = expected(&library, id);
    let foreign = expected(&library, other);
    let one = |target: &Issue, row_version: i64, state: IssueState| IssueChange {
        issue: target.id,
        row_version,
        action: IssueAction::Edit(edit("No. 9", Some(date(2026, 3, 1)), state)),
    };
    let run = |changes: Vec<IssueChange>, skipped: u8| {
        send(
            &library,
            IssueCommand::Change {
                at: None,
                subscription: id,
                changes,
                skipped,
                carry_notes: true,
                added: None,
                items: ReceivedItems::default(),
            },
        )
    };
    assert_eq!(run(Vec::new(), 0), Err(IssueRefusal::Empty));
    let arrive = || one(&current, current.row_version, IssueState::Arrived);
    assert_eq!(run(vec![arrive()], 100), Err(IssueRefusal::TooManySkipped));
    assert_eq!(
        run(vec![arrive(), arrive()], 0),
        Err(IssueRefusal::Repeated(current.id))
    );
    assert_eq!(
        run(
            vec![one(&foreign, foreign.row_version, IssueState::Arrived)],
            0
        ),
        Err(IssueRefusal::UnknownIssue(foreign.id))
    );
    assert_eq!(
        run(
            vec![one(&arrived, arrived.row_version - 1, IssueState::Late)],
            0
        ),
        Err(IssueRefusal::Stale(arrived.id))
    );
    // Receiving the expected issue makes the next one, so another may not become expected
    // afterwards in the same change (item 5.5).
    assert_eq!(
        run(
            vec![
                arrive(),
                one(&arrived, arrived.row_version, IssueState::Expected)
            ],
            0
        ),
        Err(IssueRefusal::AnotherExpected(Some(arrived.id)))
    );
    assert_eq!(expected(&library, id), current);
}

#[test]
fn closed_and_unknown_subscriptions_refuse_receiving() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let current = expected(&library, id);
    let add = |subscription| IssueCommand::Add {
        subscription,
        edit: edit("Extra", None, IssueState::Arrived),
    };
    assert_eq!(
        send(&library, add(SubscriptionId(99))),
        Err(IssueRefusal::UnknownSubscription)
    );
    library
        .db
        .execute("UPDATE subscriptions SET closed = 1 WHERE id = ?1", [id.0])
        .unwrap();
    assert_eq!(send(&library, add(id)), Err(IssueRefusal::Closed));
    assert_eq!(
        change_one(
            &library,
            id,
            &current,
            edit("No. 1", current.planned, IssueState::Arrived),
            0
        ),
        Err(IssueRefusal::Closed)
    );
}

#[test]
fn an_unexpected_issue_takes_the_counters_and_never_makes_another_expected() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    receive(&library, id, "No. 1");
    let add = |edit| {
        send(
            &library,
            IssueCommand::Add {
                subscription: id,
                edit,
            },
        )
    };
    let mut extra = edit("Suplemento", Some(date(2026, 1, 30)), IssueState::Arrived);
    extra.note = Some("Encarte especial".to_owned());
    let IssueOutput::Added { id: added } = add(extra).unwrap() else {
        panic!("expected an added issue");
    };
    let stored = issue(&library, id, added);
    assert_eq!(stored.values, [2, 0, 0]);
    assert_eq!(stored.number.as_deref(), Some("Suplemento"));
    assert_eq!(stored.note.as_deref(), Some("Encarte especial"));
    assert_eq!(lists(&library, id).0, "No. 1; Suplemento");
    let missing = edit("Especial", None, IssueState::Missing(Missing::SoldOut));
    add(missing).unwrap();
    assert_eq!(lists(&library, id).1, "Especial");
    assert_eq!(
        issues(&library, id)
            .iter()
            .filter(|issue| issue.state == IssueState::Expected)
            .count(),
        1
    );
    assert_eq!(
        add(edit("No. 3", None, IssueState::Expected)),
        Err(IssueRefusal::AnotherExpected(None))
    );
    assert_eq!(
        add(edit("", None, IssueState::Arrived)),
        Err(IssueRefusal::Invalid(vec![IssueReasons {
            issue: None,
            reasons: vec![ChangeRefusal::BadNumber],
        }]))
    );
}

#[test]
fn issues_come_newest_first_with_undated_ones_on_top() {
    let library = library();
    let id = subscribe(&library, IRREGULAR);
    receive(&library, id, "No. 1");
    let undated = expected(&library, id);
    let order: Vec<_> = issues(&library, id).iter().map(|issue| issue.id).collect();
    assert_eq!(order.first(), Some(&undated.id));
    assert_eq!(order.len(), 2);
}

#[test]
fn the_migration_keeps_the_issues_and_lets_subscription_editors_receive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    drop(ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap());
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture'),
                                                                     (2, 'bia', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'edit_subscriptions'), (2, 'serial_settings');
         INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional journal');
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15');
         INSERT INTO serial_issues (id, subscription_id, status, planned, published,
             value_x, value_y, value_z)
             VALUES (5, 1, 'expected', '2026-01-15', '2026-01-15', 1, 0, 0);
         DROP TRIGGER appearance_carousel_list_deleted; ALTER TABLE appearance DROP COLUMN carousel_model; ALTER TABLE appearance DROP COLUMN carousel_list_id; ALTER TABLE appearance DROP COLUMN carousel_count; ALTER TABLE appearance DROP COLUMN carousel_moves; DROP TRIGGER cover_index_added; DROP TRIGGER cover_index_removed; DROP TRIGGER cover_index_moved; DROP TRIGGER cover_index_link_added; DROP TRIGGER cover_index_link_removed; DROP TRIGGER cover_index_link_changed; DROP TABLE card_print_defaults; DROP TABLE card_batch_entries; DROP TABLE card_batches; DROP TABLE card_printed_fields; DROP TABLE card_designs; DROP TABLE label_print_defaults; DROP TABLE label_batch_entries; DROP TABLE label_batches; DROP TABLE label_designs; DROP TABLE print_sheets; DROP TABLE printer_adjustments; DROP TABLE record_list_invitations; DROP TABLE record_list_sharees; DROP TABLE record_list_entries; DROP TABLE record_lists; DROP TABLE subscription_vendors; DROP TABLE vendor_contacts; DROP TABLE vendors; DROP TABLE serial_items; DROP TABLE subscription_policies;
         DROP TABLE subscription_history; DROP TABLE instance_parts; DROP TABLE part_keys;
         DROP TABLE import_catalog_cursors; DROP TABLE content_versions; DROP TABLE suggestion_costs;
         DROP TABLE serial_alerts; ALTER TABLE subscriptions DROP COLUMN offers_alerts; ALTER TABLE subscriptions DROP COLUMN manual_history;
         ALTER TABLE subscriptions DROP COLUMN staff_issue_count;
         DROP TRIGGER koha_active_hold_ended;
         ALTER TABLE subscriptions DROP COLUMN opac_issue_count; ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors; PRAGMA user_version = 143;",
    )
    .unwrap();
    drop(db);
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let kept = store.issues(SubscriptionId(1)).unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        kept.first().map(|issue| (issue.id, issue.state)),
        Some((IssueId(5), IssueState::Expected))
    );
    let db = rusqlite::Connection::open(&path).unwrap();
    let receivers: Vec<i64> = db
        .prepare("SELECT staff_id FROM staff_permissions WHERE permission = 'receive_issues'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(receivers, [1]);
}

/// Names that show which list they came from, with Koha's English formula translated.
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

fn numbering() -> Box<Numbering> {
    Box::new(Numbering {
        names: NameTable::from_names(&Plain),
        factory_formula: Some("Nº {X}".to_owned()),
    })
}

fn generate(
    library: &Library,
    id: SubscriptionId,
    generate: Generate,
    planned_today: bool,
) -> Result<IssueId, IssueRefusal> {
    let command = IssueCommand::Generate {
        at: None,
        subscription: id,
        generate,
        skipped: 0,
        carry_notes: true,
        today: date(2026, 6, 1),
        planned_today,
        numbering: numbering(),
    };
    match send(library, command)? {
        IssueOutput::Generated { next } => Ok(next),
        other => panic!("expected a generated issue, got {other:?}"),
    }
}

fn delete(
    library: &Library,
    id: SubscriptionId,
    targets: &[&Issue],
) -> Result<Option<IssueId>, IssueRefusal> {
    let issues = targets
        .iter()
        .map(|issue| IssueRead {
            issue: issue.id,
            row_version: issue.row_version,
        })
        .collect();
    let command = IssueCommand::Delete {
        subscription: id,
        issues,
        numbering: numbering(),
        with_items: false,
    };
    match send(library, command)? {
        IssueOutput::Deleted { next, .. } => Ok(next),
        other => panic!("expected deleted issues, got {other:?}"),
    }
}

fn in_state(library: &Library, id: SubscriptionId, state: IssueState) -> Vec<Issue> {
    let mut found: Vec<_> = issues(library, id)
        .into_iter()
        .filter(|issue| issue.state == state)
        .collect();
    found.sort_by_key(|issue| issue.id);
    found
}

#[test]
fn deleting_in_a_change_takes_the_number_off_the_lists_and_predicts_from_the_form() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    receive(&library, id, "No. 1");
    receive(&library, id, "No. 2");
    let first = in_state(&library, id, IssueState::Arrived).remove(0);
    let current = expected(&library, id);
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![
            IssueChange {
                issue: first.id,
                row_version: first.row_version,
                action: IssueAction::Delete {
                    number: "No. 1".to_owned(),
                    published: first.published,
                    note: None,
                },
            },
            IssueChange {
                issue: current.id,
                row_version: current.row_version,
                action: IssueAction::Delete {
                    number: "No. 3".to_owned(),
                    published: Some(date(2026, 3, 20)),
                    note: Some("Não veio".to_owned()),
                },
            },
        ],
        skipped: 0,
        carry_notes: true,
        added: None,
        items: ReceivedItems::default(),
    };
    let IssueOutput::Changed {
        next: Some(next), ..
    } = send(&library, command).unwrap()
    else {
        panic!("expected a new expected issue");
    };
    // Koha's `DelIssue` leaves the separators (item 13).
    assert_eq!(lists(&library, id).0, "; No. 2");
    let following = expected(&library, id);
    assert_eq!(following.id, next);
    assert_eq!(following.planned, Some(date(2026, 4, 20)));
    assert_eq!(following.values, [4, 0, 0]);
    assert_eq!(following.note.as_deref(), Some("Não veio"));
    assert_eq!(issues(&library, id).len(), 2);
}

#[test]
fn a_deleted_expected_issue_needs_its_published_date_in_a_dated_change() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let current = expected(&library, id);
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![IssueChange {
            issue: current.id,
            row_version: current.row_version,
            action: IssueAction::Delete {
                number: "No. 1".to_owned(),
                published: None,
                note: Some("n".repeat(2001)),
            },
        }],
        skipped: 0,
        carry_notes: true,
        added: None,
        items: ReceivedItems::default(),
    };
    assert_eq!(
        send(&library, command),
        Err(IssueRefusal::Invalid(vec![IssueReasons {
            issue: Some(current.id),
            reasons: vec![ChangeRefusal::NoteTooLong, ChangeRefusal::NoPublishedDate],
        }]))
    );
    assert_eq!(expected(&library, id), current);
}

#[test]
fn generate_next_writes_numbers_as_the_subscription_reads_them() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let next = generate(&library, id, Generate::Arrived(2), false).unwrap();
    // The factory pattern reads through its translated formula (names.rs).
    assert_eq!(
        lists(&library, id),
        ("Nº 1; Nº 2".to_owned(), String::new())
    );
    let following = expected(&library, id);
    assert_eq!(following.id, next);
    assert_eq!(following.planned, Some(date(2026, 3, 15)));
    assert_eq!(following.values, [3, 0, 0]);
    let arrived = in_state(&library, id, IssueState::Arrived);
    assert_eq!(arrived.len(), 2);
    assert!(arrived.iter().all(|issue| issue.number.is_none()));

    generate(&library, id, Generate::Late, true).unwrap();
    let late = in_state(&library, id, IssueState::Late);
    assert_eq!(late.len(), 1);
    // The marked issue is planned today; the new one keeps its predicted date.
    assert_eq!(
        late.first().and_then(|issue| issue.planned),
        Some(date(2026, 6, 1))
    );
    assert_eq!(expected(&library, id).planned, Some(date(2026, 4, 15)));
    assert_eq!(lists(&library, id).0, "Nº 1; Nº 2");
}

#[test]
fn generating_many_stops_once_the_subscription_has_expired() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let end = library
        .store
        .subscription(id)
        .unwrap()
        .unwrap()
        .end_date
        .unwrap();
    generate(&library, id, Generate::Arrived(99), false).unwrap();
    let arrived = in_state(&library, id, IssueState::Arrived);
    let following = expected(&library, id);
    // It stops as soon as the latest planned date reaches the end date.
    assert!(following.planned.unwrap() >= end);
    assert!(arrived.iter().all(|issue| issue.planned.unwrap() < end));
    assert!(arrived.len() < 99);
}

#[test]
fn without_an_expected_issue_generate_next_follows_the_latest_one() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    receive(&library, id, "No. 1");
    library
        .db
        .execute("DELETE FROM serial_issues WHERE status = 'expected'", [])
        .unwrap();
    let before = issues(&library, id);
    generate(&library, id, Generate::Late, true).unwrap();
    // No issue changed; the new one follows the latest, planned today (item 16).
    let after = issues(&library, id);
    assert_eq!(after.len(), 2);
    assert!(before.iter().all(|issue| after.contains(issue)));
    let following = expected(&library, id);
    assert_eq!(following.planned, Some(date(2026, 6, 1)));
    assert_eq!(following.published, Some(date(2026, 2, 15)));
    assert_eq!(following.values, [3, 0, 0]);

    library.db.execute("DELETE FROM serial_issues", []).unwrap();
    generate(&library, id, Generate::Late, false).unwrap();
    // With no issue at all, the first expected issue, where the counters stand.
    let first = expected(&library, id);
    assert_eq!(first.planned, Some(date(2026, 1, 15)));
    assert_eq!(first.values, [3, 0, 0]);
}

#[test]
fn deleting_from_the_list_uses_the_stored_issue_and_replaces_the_expected_one() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    generate(&library, id, Generate::Arrived(2), false).unwrap();
    let arrived = in_state(&library, id, IssueState::Arrived);
    let current = expected(&library, id);
    assert_eq!(delete(&library, id, &[]), Err(IssueRefusal::Empty));
    let stale = Issue {
        row_version: current.row_version + 1,
        ..current.clone()
    };
    assert_eq!(
        delete(&library, id, &[&stale]),
        Err(IssueRefusal::Stale(current.id))
    );
    let first = arrived.first().unwrap();
    let next = delete(&library, id, &[first, &current]).unwrap().unwrap();
    assert_eq!(lists(&library, id).0, "; Nº 2");
    let following = expected(&library, id);
    assert_eq!(following.id, next);
    assert_eq!(following.planned, Some(date(2026, 4, 15)));
    assert_eq!(following.note, None);
    assert_eq!(issues(&library, id).len(), 2);
}

#[test]
fn generate_next_refuses_bad_counts_and_closed_subscriptions() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    for count in [0, 100] {
        assert_eq!(
            generate(&library, id, Generate::Arrived(count), false),
            Err(IssueRefusal::BadCount)
        );
    }
    library
        .db
        .execute("UPDATE subscriptions SET closed = 1 WHERE id = ?1", [id.0])
        .unwrap();
    assert_eq!(
        generate(&library, id, Generate::Late, false),
        Err(IssueRefusal::Closed)
    );
    assert_eq!(issues(&library, id).len(), 1);
}

#[test]
fn a_change_adds_its_unexpected_issue_after_the_others_or_writes_nothing() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    let current = expected(&library, id);
    let change = |added: IssueEdit, number: &str| IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![IssueChange {
            issue: current.id,
            row_version: current.row_version,
            action: IssueAction::Edit(edit(number, current.planned, IssueState::Arrived)),
        }],
        skipped: 0,
        carry_notes: false,
        added: Some(added),
        items: ReceivedItems::default(),
    };
    // Every reason at once, the changed issue's and the added one's, and nothing written.
    let mut long = edit("", None, IssueState::Arrived);
    long.note = Some("x".repeat(2_001));
    assert_eq!(
        send(&library, change(long, "")),
        Err(IssueRefusal::Invalid(vec![
            IssueReasons {
                issue: Some(current.id),
                reasons: vec![ChangeRefusal::BadNumber],
            },
            IssueReasons {
                issue: None,
                reasons: vec![ChangeRefusal::BadNumber, ChangeRefusal::NoteTooLong],
            },
        ]))
    );
    assert_eq!(issues(&library, id), vec![current.clone()]);
    // The next expected issue exists once the change is made: an added expected one is
    // refused then, and the change with it.
    assert_eq!(
        send(
            &library,
            change(edit("Extra", None, IssueState::Expected), "No. 1")
        ),
        Err(IssueRefusal::AnotherExpected(None))
    );
    assert_eq!(issues(&library, id), vec![current.clone()]);
    let extra = edit("Suplemento", Some(date(2026, 1, 30)), IssueState::Arrived);
    let IssueOutput::Changed {
        next: Some(next),
        added: Some(added),
        ..
    } = send(&library, change(extra, "No. 1")).unwrap()
    else {
        panic!("expected a change that adds an issue");
    };
    assert_eq!(issue(&library, id, added).values, [2, 0, 0]);
    assert_eq!(issue(&library, id, next).state, IssueState::Expected);
    assert_eq!(lists(&library, id).0, "No. 1; Suplemento");
    // Alone, the added line is a change too.
    let only = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: Vec::new(),
        skipped: 0,
        carry_notes: false,
        added: Some(edit("Especial", None, IssueState::Missing(Missing::Lost))),
        items: ReceivedItems::default(),
    };
    let IssueOutput::Changed {
        next: None,
        added: Some(_),
        ..
    } = send(&library, only).unwrap()
    else {
        panic!("expected an added issue");
    };
    assert_eq!(lists(&library, id).1, "Especial");
}

#[test]
fn manual_history_keeps_the_lists_but_an_added_issue_still_joins_them() {
    let library = library();
    let id = subscribe(&library, MONTHLY);
    receive(&library, id, "No. 1");
    library
        .db
        .execute(
            "UPDATE subscriptions SET manual_history = 1 WHERE id = ?1",
            [id.0],
        )
        .unwrap();
    // Changing and deleting issues leave the lists (Koha: `ModSerialStatus`, `DelIssue`).
    receive(&library, id, "No. 2");
    let current = expected(&library, id);
    change_one(
        &library,
        id,
        &current,
        edit(
            "No. 3",
            current.planned,
            IssueState::Missing(Missing::Plain),
        ),
        0,
    )
    .unwrap();
    assert_eq!(lists(&library, id), ("No. 1".to_owned(), String::new()));
    // An issue added by hand still joins them, as Koha's `NewIssue` ignores the flag.
    send(
        &library,
        IssueCommand::Add {
            subscription: id,
            edit: edit("Suplemento", Some(date(2026, 4, 2)), IssueState::Arrived),
        },
    )
    .unwrap();
    assert_eq!(
        lists(&library, id),
        ("No. 1; Suplemento".to_owned(), String::new())
    );
}
