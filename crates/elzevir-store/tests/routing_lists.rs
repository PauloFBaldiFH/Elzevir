// SPDX-License-Identifier: GPL-3.0-or-later
//! Routing lists in the store (docs/specs/serials/routing-lists.md, items 1 to 7 and 10),
//! with fictional patrons.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::routing_lists::{
    RoutingChange, RoutingHoldsOutput, RoutingListCommand, RoutingListOutput, RoutingListRefusal,
    RoutingLists, RoutingListsError, RoutingMove,
};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::serial::routing::MAX_PATRONS;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const LIA: PatronId = PatronId(5);
const RUI: PatronId = PatronId(6);
const EVA: PatronId = PatronId(7);
const GONE: PatronId = PatronId(8);
const JOURNAL: SubscriptionId = SubscriptionId(1);
const BULLETIN: SubscriptionId = SubscriptionId(2);
const DESK: StaffId = StaffId(1);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'routing_lists');
         INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Norte');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires, anonymized_at)
             VALUES (5, 'L-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01', NULL),
                    (6, 'L-6', 'Inventada', 'Rui', 2, 1, '2026-01-01', '2027-01-01', NULL),
                    (7, 'L-7', 'Imaginária', NULL, 1, 1, '2026-01-01', '2027-01-01', NULL),
                    (8, 'anon-8', '', NULL, 1, 1, '2026-01-01', '2027-01-01',
                     '2026-06-01T00:00:00Z');
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal'), (2, 'A bulletin');
         INSERT INTO instances (id, work_id, title)
             VALUES (10, 1, 'A fictional journal'), (20, 2, 'A bulletin');
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15'),
                    (2, 20, 2, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15');",
    )
    .unwrap();
    (dir, store, db)
}

fn change(
    store: &ElzevirStore,
    subscription: SubscriptionId,
    change: RoutingChange,
) -> Result<RoutingListOutput, RoutingListsError> {
    let row_version = store.routing_list(subscription).unwrap().row_version;
    store.change_routing_list(
        DESK,
        RoutingListCommand {
            subscription,
            row_version,
            change,
        },
    )
}

/// The list's patrons in order, with what staff read of each.
fn listed(store: &ElzevirStore, subscription: SubscriptionId) -> Vec<(PatronId, String)> {
    store
        .routing_list(subscription)
        .unwrap()
        .patrons
        .into_iter()
        .map(|it| {
            (
                it.patron,
                format!(
                    "{} {} {} {}",
                    it.given_names, it.surname, it.card, it.home_branch
                ),
            )
        })
        .collect()
}

fn order(store: &ElzevirStore, subscription: SubscriptionId) -> Vec<PatronId> {
    listed(store, subscription)
        .into_iter()
        .map(|(patron, _)| patron)
        .collect()
}

fn refused(refusal: RoutingListRefusal) -> Result<RoutingListOutput, RoutingListsError> {
    Err(RoutingListsError::Refused(refusal))
}

#[test]
fn patrons_join_the_end_and_a_repeat_changes_nothing() {
    let (_dir, store, _db) = institution();
    assert_eq!(store.routing_list(JOURNAL).unwrap().row_version, 0);
    assert_eq!(
        change(&store, JOURNAL, RoutingChange::Add(vec![RUI, LIA])),
        Ok(RoutingListOutput {
            row_version: 1,
            joined: 2,
            already: 0,
            holds: RoutingHoldsOutput::default(),
        })
    );
    assert_eq!(
        change(&store, JOURNAL, RoutingChange::Add(vec![LIA, EVA, EVA])),
        Ok(RoutingListOutput {
            row_version: 2,
            joined: 1,
            already: 2,
            holds: RoutingHoldsOutput::default(),
        })
    );
    assert_eq!(
        listed(&store, JOURNAL),
        [
            (RUI, "Rui Inventada L-6 Norte".to_owned()),
            (LIA, "Lia Fictícia L-5 Central".to_owned()),
            (EVA, " Imaginária L-7 Central".to_owned()),
        ]
    );
    // Another subscription's list is its own.
    assert!(order(&store, BULLETIN).is_empty());
}

#[test]
fn moving_and_removing_keep_positions_without_gaps() {
    let (_dir, store, db) = institution();
    change(&store, JOURNAL, RoutingChange::Add(vec![LIA, RUI, EVA])).unwrap();
    let to_first = RoutingChange::Move {
        patron: EVA,
        position: 1,
    };
    change(&store, JOURNAL, to_first).unwrap();
    assert_eq!(order(&store, JOURNAL), [EVA, LIA, RUI]);
    let past_the_end = RoutingChange::Move {
        patron: EVA,
        position: 40,
    };
    change(&store, JOURNAL, past_the_end).unwrap();
    assert_eq!(order(&store, JOURNAL), [LIA, RUI, EVA]);
    change(&store, JOURNAL, RoutingChange::Remove(RUI)).unwrap();
    assert_eq!(order(&store, JOURNAL), [LIA, EVA]);
    let positions: Vec<i64> = db
        .prepare("SELECT position FROM routing_list_patrons ORDER BY position")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(positions, [1, 2]);
    assert_eq!(
        change(&store, JOURNAL, RoutingChange::Remove(RUI)),
        refused(RoutingListRefusal::NotOnList(RUI))
    );
}

#[test]
fn saving_the_page_moves_each_changed_patron_in_turn_then_keeps_the_note() {
    let (_dir, store, _db) = institution();
    change(&store, JOURNAL, RoutingChange::Add(vec![LIA, RUI, EVA])).unwrap();
    // Lia typed 3 and Eva typed 1: Lia goes last, then Eva first.
    let save = RoutingChange::Save {
        moves: vec![
            RoutingMove {
                patron: LIA,
                position: 3,
            },
            RoutingMove {
                patron: EVA,
                position: 1,
            },
        ],
        note: " Two days each. ".into(),
    };
    change(&store, JOURNAL, save).unwrap();
    assert_eq!(order(&store, JOURNAL), [EVA, RUI, LIA]);
    let list = store.routing_list(JOURNAL).unwrap();
    assert_eq!(list.note.as_deref(), Some("Two days each."));
    // A patron no longer on the list refuses the whole save, note included.
    change(&store, JOURNAL, RoutingChange::Remove(RUI)).unwrap();
    let stale = RoutingChange::Save {
        moves: vec![RoutingMove {
            patron: RUI,
            position: 1,
        }],
        note: String::new(),
    };
    assert_eq!(
        change(&store, JOURNAL, stale),
        refused(RoutingListRefusal::NotOnList(RUI))
    );
    let list = store.routing_list(JOURNAL).unwrap();
    assert_eq!(list.note.as_deref(), Some("Two days each."));
    assert_eq!(order(&store, JOURNAL), [EVA, LIA]);
}

#[test]
fn the_note_is_kept_trimmed_and_deleting_takes_everything() {
    let (_dir, store, db) = institution();
    change(
        &store,
        JOURNAL,
        RoutingChange::Note("  Pass it on within a week. ".into()),
    )
    .unwrap();
    change(&store, JOURNAL, RoutingChange::Add(vec![LIA])).unwrap();
    let list = store.routing_list(JOURNAL).unwrap();
    assert_eq!(list.note.as_deref(), Some("Pass it on within a week."));
    assert_eq!(
        change(&store, JOURNAL, RoutingChange::Note("x".repeat(2_001))),
        refused(RoutingListRefusal::NoteTooLong(2_001))
    );
    change(&store, JOURNAL, RoutingChange::Note("   ".into())).unwrap();
    assert_eq!(store.routing_list(JOURNAL).unwrap().note, None);
    change(&store, JOURNAL, RoutingChange::Delete).unwrap();
    assert_eq!(
        store.routing_list(JOURNAL).unwrap(),
        elzevir_app::routing_lists::RoutingList::default()
    );
    let rows: i64 = db
        .query_row(
            "SELECT (SELECT count(*) FROM routing_lists)
                  + (SELECT count(*) FROM routing_list_patrons)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rows, 0);
    // Each change is audited, by patron number only; a refused one is not.
    let audited: Vec<String> = db
        .prepare("SELECT command FROM audit_log WHERE kind = 'routing_lists.change' ORDER BY seq")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(audited.len(), 4);
    assert!(
        audited
            .iter()
            .all(|command| !command.contains("Fictícia") && !command.contains("L-5")),
        "{audited:?}"
    );
}

#[test]
fn a_change_on_a_list_read_before_another_change_is_refused() {
    let (_dir, store, _db) = institution();
    change(&store, JOURNAL, RoutingChange::Add(vec![LIA])).unwrap();
    let stale = RoutingListCommand {
        subscription: JOURNAL,
        row_version: 0,
        change: RoutingChange::Add(vec![RUI]),
    };
    assert_eq!(
        store.change_routing_list(DESK, stale),
        refused(RoutingListRefusal::Changed)
    );
    assert_eq!(order(&store, JOURNAL), [LIA]);
}

#[test]
fn unknown_or_anonymized_patrons_and_subscriptions_are_refused() {
    let (_dir, store, _db) = institution();
    assert_eq!(
        change(&store, JOURNAL, RoutingChange::Add(vec![LIA, GONE])),
        refused(RoutingListRefusal::UnknownPatron(GONE))
    );
    assert_eq!(
        change(&store, JOURNAL, RoutingChange::Add(vec![PatronId(99)])),
        refused(RoutingListRefusal::UnknownPatron(PatronId(99)))
    );
    assert!(order(&store, JOURNAL).is_empty());
    let unknown = RoutingListCommand {
        subscription: SubscriptionId(9),
        row_version: 0,
        change: RoutingChange::Delete,
    };
    assert_eq!(
        store.change_routing_list(DESK, unknown),
        refused(RoutingListRefusal::UnknownSubscription(SubscriptionId(9)))
    );
}

#[test]
fn a_list_holds_at_most_its_limit_and_goes_with_its_subscription() {
    let (_dir, store, db) = institution();
    db.execute(
        "WITH RECURSIVE n(id) AS (SELECT 100 UNION ALL SELECT id + 1 FROM n WHERE id < ?1)
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
         SELECT id, 'F-' || id, 'Fictício', 1, 1, '2026-01-01', '2027-01-01' FROM n",
        [i64::try_from(99 + MAX_PATRONS).unwrap()],
    )
    .unwrap();
    let many: Vec<PatronId> = (100..100 + MAX_PATRONS)
        .map(|id| PatronId(i64::try_from(id).unwrap()))
        .collect();
    change(&store, JOURNAL, RoutingChange::Add(many)).unwrap();
    assert_eq!(
        change(&store, JOURNAL, RoutingChange::Add(vec![LIA])),
        refused(RoutingListRefusal::TooMany)
    );
    assert_eq!(order(&store, JOURNAL).len(), MAX_PATRONS);
    db.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM subscriptions WHERE id = 1;")
        .unwrap();
    let rows: i64 = db
        .query_row("SELECT count(*) FROM routing_list_patrons", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(rows, 0);
}

#[test]
fn the_slip_names_the_first_item_s_holding_branch_or_the_subscription_s() {
    let (_dir, store, db) = institution();
    // No Item: the subscription's branch.
    assert_eq!(store.slip_branch(BULLETIN).unwrap(), Some(BranchId(2)));
    db.execute_batch(
        "INSERT INTO circulation_policies (id, name) VALUES (1, 'Periódicos');
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
             VALUES (40, 10, 1, 2, 1), (41, 10, 1, 1, 1);
         INSERT INTO serial_issues (id, subscription_id, status, published,
                                    value_x, value_y, value_z)
             VALUES (60, 1, 'arrived', '2026-03-15', 3, 0, 0),
                    (61, 1, 'arrived', '2026-02-15', 2, 0, 0);
         INSERT INTO serial_items (item_id, issue_id) VALUES (40, 60), (41, 61);",
    )
    .unwrap();
    // The Item of the earliest published issue, and where it is now, not its home.
    assert_eq!(store.slip_branch(JOURNAL).unwrap(), Some(BranchId(1)));
    // An Item of no issue comes first.
    db.execute(
        "INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
         VALUES (42, 10, 2, 2, 1)",
        [],
    )
    .unwrap();
    assert_eq!(store.slip_branch(JOURNAL).unwrap(), Some(BranchId(2)));
    assert_eq!(store.slip_branch(SubscriptionId(9)).unwrap(), None);
}
