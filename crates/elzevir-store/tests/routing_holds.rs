// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds placed in a routing list's order as its slip is printed
//! (docs/specs/serials/routing-lists.md, items 14 to 16), with fictional patrons.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::routing_lists::{
    RoutingChange, RoutingHoldsOutput, RoutingListCommand, RoutingListRefusal, RoutingLists,
    RoutingListsError,
};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const LIA: PatronId = PatronId(5);
const RUI: PatronId = PatronId(6);
const EVA: PatronId = PatronId(7);
const JOURNAL: SubscriptionId = SubscriptionId(1);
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
                     '2026-06-01T00:00:00Z'),
                    (9, 'L-9', 'Outra', 'Ana', 1, 1, '2026-01-01', '2027-01-01', NULL),
                    (10, 'L-10', 'Mais', 'Bia', 1, 1, '2026-01-01', '2027-01-01', NULL);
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

fn listed(store: &ElzevirStore, patrons: Vec<PatronId>) -> i64 {
    store
        .change_routing_list(
            DESK,
            RoutingListCommand {
                subscription: JOURNAL,
                row_version: 0,
                change: RoutingChange::Add(patrons),
            },
        )
        .unwrap()
        .row_version
}

fn print(
    store: &ElzevirStore,
    subscription: SubscriptionId,
    row_version: i64,
) -> Result<RoutingHoldsOutput, RoutingListsError> {
    store
        .change_routing_list(
            DESK,
            RoutingListCommand {
                subscription,
                row_version,
                change: RoutingChange::PlaceHolds {
                    at: "2026-12-15T10:00:00-03:00[America/Sao_Paulo]"
                        .parse()
                        .unwrap(),
                },
            },
        )
        .map(|output| {
            // Printing leaves the list, and so its version, as it was.
            assert_eq!(output.row_version, row_version);
            output.holds
        })
}

/// One hold: patron, priority, Item, pickup branch and state.
type Hold = (i64, i64, Option<i64>, i64, Option<String>);

/// The record's holds.
fn holds(db: &rusqlite::Connection) -> Vec<Hold> {
    db.prepare(
        "SELECT patron_id, priority, item_id, pickup_id, found FROM holds
         WHERE instance_id = 10 ORDER BY found IS NOT NULL, priority, id",
    )
    .unwrap()
    .query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

#[test]
fn printing_moves_queued_holds_places_new_ones_and_leaves_the_others() {
    let (_dir, store, db) = institution();
    // The record's only Item is at Norte, so the slip's branch is Norte (2).
    db.execute_batch(
        "INSERT INTO circulation_policies (id, name) VALUES (1, 'Periódicos');
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
             VALUES (40, 10, 1, 2, 1);
         INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                            created_at, item_level)
             VALUES (1, 9, 10, NULL, 1, 1, '2026-12-01', '2026-12-01', 0),
                    (2, 5, 10, NULL, 1, 2, '2026-12-02', '2026-12-02', 0),
                    (3, 6, 10, 40, 1, 3, '2026-12-03', '2026-12-03', 1);
         INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                            created_at, found, waiting_since)
             VALUES (4, 10, 10, 40, 1, 0, '2026-12-01', '2026-12-01', 'W', '2026-12-10');",
    )
    .unwrap();
    // The slip's new hold is told like any other (renewal-and-hold-placed-notices.md, item 4).
    db.execute_batch(
        "UPDATE circulation_settings SET hold_placed_library_email = 1;
         UPDATE branches SET email = 'balcao@example.org';",
    )
    .unwrap();
    let version = listed(&store, vec![LIA, EVA, RUI, PatronId(10)]);
    let output = print(&store, JOURNAL, version).unwrap();
    assert_eq!(
        output,
        RoutingHoldsOutput {
            placed: 1,
            moved: 1,
            left: 2,
        }
    );
    // Lia's hold moves to position 1 and is picked up at the slip's branch. Eva's new
    // hold asks for position 2, which Ana's older hold keeps (Koha's `FixPriority` after
    // `AddReserve`). Rui's hold for one Item and Bia's waiting hold stay as they were.
    assert_eq!(
        holds(&db),
        [
            (5, 1, None, 2, None),
            (9, 2, None, 1, None),
            (7, 3, None, 2, None),
            (6, 4, Some(40), 1, None),
            (10, 0, Some(40), 1, Some("W".to_owned())),
        ]
    );
    // Printing again moves Eva's hold, now held, to her position.
    print(&store, JOURNAL, version).unwrap();
    assert_eq!(
        holds(&db)
            .iter()
            .map(|(patron, priority, ..)| (*patron, *priority))
            .collect::<Vec<_>>(),
        [(5, 1), (7, 2), (9, 3), (6, 4), (10, 0)]
    );
    let audited: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'routing_lists.place_holds'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(audited, 2);
    let told: (i64, i64) = db
        .query_row(
            "SELECT count(*), min(patron_id) FROM notices WHERE kind = 'HOLDPLACED'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        told,
        (1, EVA.0),
        "one new hold, and none for a hold that moved"
    );
}

#[test]
fn printing_needs_the_list_as_read_and_a_subscription() {
    let (_dir, store, db) = institution();
    let version = listed(&store, vec![LIA, EVA]);
    assert_eq!(
        print(&store, JOURNAL, version - 1),
        Err(RoutingListsError::Refused(RoutingListRefusal::Changed))
    );
    assert_eq!(
        print(&store, SubscriptionId(9), 0),
        Err(RoutingListsError::Refused(
            RoutingListRefusal::UnknownSubscription(SubscriptionId(9))
        ))
    );
    assert!(holds(&db).is_empty());
    // With no Item, the holds are picked up at the subscription's branch.
    print(&store, JOURNAL, version).unwrap();
    assert_eq!(holds(&db), [(5, 1, None, 1, None), (7, 2, None, 1, None)]);
}
