// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's places on routing lists as they read them, and when they are anonymized,
//! exported and merged (docs/specs/serials/routing-lists.md, items 17 to 19 and 24), with
//! fictional patrons.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::WriteCommand;
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{PatronCommand, PatronDesk};
use elzevir_app::routing_lists::{PatronRoutingList, RoutingLists};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use serde_json::json;

const LIA: PatronId = PatronId(5);
const RUI: PatronId = PatronId(6);

/// Two subscriptions with lists: the journal names Eva, Lia, Rui and Ana; the bulletin
/// names Rui and Lia.
fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Norte');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
             VALUES (5, 'L-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01'),
                    (6, 'L-6', 'Inventada', 'Rui', 1, 1, '2026-01-01', '2027-01-01'),
                    (7, 'L-7', 'Imaginária', 'Eva', 1, 1, '2026-01-01', '2027-01-01'),
                    (9, 'L-9', 'Outra', 'Ana', 1, 1, '2026-01-01', '2027-01-01');
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal'), (2, 'A bulletin');
         INSERT INTO instances (id, work_id, title)
             VALUES (10, 1, 'A fictional journal'), (20, 2, 'A bulletin');
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15'),
                    (2, 20, 2, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15');
         INSERT INTO routing_lists (subscription_id, note, row_version)
             VALUES (1, 'Pass it on within a week', 3), (2, NULL, 1);
         INSERT INTO routing_list_patrons (subscription_id, patron_id, position)
             VALUES (1, 7, 1), (1, 5, 2), (1, 6, 3), (1, 9, 4), (2, 6, 1), (2, 5, 2);",
    )
    .unwrap();
    (dir, store, db)
}

/// The patrons of `subscription`'s list in order, then the list's note and version.
fn list(db: &rusqlite::Connection, subscription: i64) -> (Vec<i64>, Option<String>, i64) {
    let patrons = db
        .prepare(
            "SELECT patron_id, position FROM routing_list_patrons WHERE subscription_id = ?1
             ORDER BY position",
        )
        .unwrap()
        .query_map([subscription], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .zip(1..)
        .map(|((patron, position), expected)| {
            assert_eq!(position, expected, "positions run 1 to N");
            patron
        })
        .collect();
    let (note, version) = db
        .query_row(
            "SELECT note, row_version FROM routing_lists WHERE subscription_id = ?1",
            [subscription],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    (patrons, note, version)
}

#[test]
fn anonymizing_removes_the_patron_from_every_list_and_numbers_them_again() {
    let (_dir, store, db) = institution();
    store
        .submit(WriteCommand::Patrons(PatronCommand::Anonymize(LIA)))
        .unwrap()
        .wait()
        .unwrap();
    let note = Some("Pass it on within a week".to_owned());
    // Each list gets a new version, so a page read before refuses its change.
    assert_eq!(list(&db, 1), (vec![7, 6, 9], note, 4));
    assert_eq!(list(&db, 2), (vec![6], None, 2));
}

#[test]
fn the_export_carries_the_lists_with_title_branch_and_position() {
    let (_dir, store, _db) = institution();
    let document = store.export(LIA).unwrap().unwrap();
    assert_eq!(
        document["routing_lists"],
        json!([
            {"title": "A bulletin", "branch": "Norte", "position": 2},
            {"title": "A fictional journal", "branch": "Central", "position": 2},
        ])
    );
    let eva = store.export(PatronId(7)).unwrap().unwrap();
    assert_eq!(
        eva["routing_lists"],
        json!([{"title": "A fictional journal", "branch": "Central", "position": 1}])
    );
}

#[test]
fn merging_gives_the_kept_patron_the_better_place_of_the_two() {
    let (_dir, store, db) = institution();
    db.execute_batch(
        "INSERT INTO works (id, title) VALUES (3, 'A gazette');
         INSERT INTO instances (id, work_id, title) VALUES (30, 3, 'A gazette');
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             VALUES (3, 30, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15');
         INSERT INTO routing_lists (subscription_id, note, row_version) VALUES (3, NULL, 1);
         INSERT INTO routing_list_patrons (subscription_id, patron_id, position)
             VALUES (3, 9, 1), (3, 6, 2);",
    )
    .unwrap();
    // Lia is kept and Rui's record goes.
    store
        .submit(WriteCommand::Patrons(PatronCommand::Enrolment(
            EnrolmentCommand::Merge {
                keeper: LIA,
                cardnumber: "L-6".to_owned(),
                today: jiff::civil::date(2026, 12, 15),
            },
        )))
        .unwrap()
        .wait()
        .unwrap();
    let note = Some("Pass it on within a week".to_owned());
    // Lia (2) was ahead of Rui (3): she keeps her place and his goes.
    assert_eq!(list(&db, 1), (vec![7, 5, 9], note, 4));
    // Rui (1) was ahead of Lia (2): she takes his place.
    assert_eq!(list(&db, 2), (vec![5], None, 2));
    // A list naming Rui alone names Lia in his place.
    assert_eq!(list(&db, 3), (vec![9, 5], None, 2));
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM routing_list_patrons WHERE patron_id = ?1",
            [RUI.0],
            |row| row.get::<_, i64>(0),
        )
        .unwrap(),
        0
    );
}

#[test]
fn a_patron_reads_the_lists_that_name_them_by_title() {
    let (_dir, store, db) = institution();
    db.execute("UPDATE instances SET opac_hidden = 1 WHERE id = 20", [])
        .unwrap();
    assert_eq!(
        store.patron_routing_lists(LIA).unwrap(),
        [
            PatronRoutingList {
                subscription: SubscriptionId(2),
                instance: InstanceId(20),
                title: "A bulletin".to_owned(),
                branch: "Norte".to_owned(),
                position: 2,
                opac_hidden: true,
            },
            PatronRoutingList {
                subscription: SubscriptionId(1),
                instance: InstanceId(10),
                title: "A fictional journal".to_owned(),
                branch: "Central".to_owned(),
                position: 2,
                opac_hidden: false,
            },
        ]
    );
    assert_eq!(store.patron_routing_lists(PatronId(99)).unwrap(), []);
}
