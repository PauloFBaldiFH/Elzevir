// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's lists when they are anonymized, exported and merged
//! (docs/specs/opac/lists.md, items 27 to 29).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patron_lists::{
    PatronListChange, PatronListCommand, PatronListLine, PatronListOutput, PatronLists,
};
use elzevir_app::patrons::{PatronCommand, PatronDesk};
use elzevir_app::record_lists::ListId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{ListName, ListSort, ListStanding};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use serde_json::json;

const LIA: PatronId = PatronId(5);
const RUI: PatronId = PatronId(6);
const EVA: PatronId = PatronId(7);
const NOVEL: InstanceId = InstanceId(10);
const ATLAS: InstanceId = InstanceId(20);
/// The moment the tests start from.
const START: i64 = 1_796_000_000;

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
             VALUES (5, 'L-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01'),
                    (6, 'L-6', 'Inventada', 'Rui', 1, 1, '2026-01-01', '2027-01-01'),
                    (7, 'L-7', 'Imaginária', 'Eva', 1, 1, '2026-01-01', '2027-01-01');
         INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'A fictional atlas');
         INSERT INTO instances (id, work_id, title, opac_hidden)
             VALUES (10, 1, 'A fictional novel', 0), (20, 2, 'A fictional atlas', 0);",
    )
    .unwrap();
    (dir, store, db)
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn create(
    store: &ElzevirStore,
    patron: PatronId,
    name: &str,
    instances: Vec<InstanceId>,
) -> ListId {
    let output = store
        .change_patron_list(PatronListCommand {
            patron,
            change: PatronListChange::Create {
                name: ListName::parse(name).unwrap(),
                sort: ListSort::Title,
                instances,
            },
            at: Timestamp::from_second(START).unwrap(),
        })
        .unwrap();
    match output {
        PatronListOutput::Saved(list) => list,
        other @ PatronListOutput::Deleted(_) => panic!("expected a list, got {other:?}"),
    }
}

fn share(db: &rusqlite::Connection, list: ListId, patron: PatronId) {
    db.execute(
        "INSERT INTO record_list_sharees (list_id, patron_id, accepted_at) VALUES (?1, ?2, ?3)",
        (list.0, patron.0, START + 100),
    )
    .unwrap();
}

/// Marks `instance` on `list` as added by `patron`.
fn added_by(db: &rusqlite::Connection, list: ListId, instance: InstanceId, patron: PatronId) {
    db.execute(
        "INSERT INTO record_list_entries (list_id, instance_id, added_at, added_by)
         VALUES (?1, ?2, ?3, ?4)",
        (list.0, instance.0, START + 200, patron.0),
    )
    .unwrap();
}

fn adder(db: &rusqlite::Connection, list: ListId, instance: InstanceId) -> Option<i64> {
    db.query_row(
        "SELECT added_by FROM record_list_entries WHERE list_id = ?1 AND instance_id = ?2",
        (list.0, instance.0),
        |row| row.get(0),
    )
    .unwrap()
}

fn count(db: &rusqlite::Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn lines(store: &ElzevirStore, patron: PatronId) -> Vec<(String, ListStanding)> {
    store
        .patron_lists(patron)
        .unwrap()
        .into_iter()
        .map(|line: PatronListLine| (line.name, line.standing))
        .collect()
}

#[test]
fn anonymizing_deletes_the_patron_s_lists_and_keeps_what_they_added_elsewhere() {
    let (_dir, store, db) = institution();
    let club = create(&store, LIA, "Clube de leitura", vec![NOVEL, ATLAS]);
    share(&db, club, RUI);
    db.execute(
        "INSERT INTO record_list_invitations (key_hash, list_id, expires_at) VALUES (?1, ?2, ?3)",
        ("a".repeat(64), club.0, START + 1_000_000),
    )
    .unwrap();
    let poems = create(&store, RUI, "Poesia", vec![ATLAS]);
    share(&db, poems, LIA);
    added_by(&db, poems, NOVEL, LIA);

    submit(&store, WriteCommand::Patrons(PatronCommand::Anonymize(LIA)));

    assert_eq!(
        count(&db, "SELECT count(*) FROM record_lists WHERE patron_id = 5"),
        0
    );
    for table in [
        "record_list_invitations",
        "record_list_sharees WHERE patron_id = 5",
        "record_list_entries WHERE added_by = 5",
    ] {
        assert_eq!(
            count(&db, &format!("SELECT count(*) FROM {table}")),
            0,
            "{table}"
        );
    }
    // Only Rui's list is left, with both titles, the one Lia added now nobody's.
    assert_eq!(count(&db, "SELECT count(*) FROM record_list_entries"), 2);
    assert_eq!(adder(&db, poems, NOVEL), None);
    assert_eq!(
        lines(&store, RUI),
        [("Poesia".to_owned(), ListStanding::Owner)]
    );
    assert!(
        store
            .patron_list(RUI, poems)
            .unwrap()
            .unwrap()
            .sharees
            .is_empty()
    );
}

#[test]
fn the_export_carries_the_patron_s_lists_without_a_link_key() {
    let (_dir, store, db) = institution();
    let club = create(&store, LIA, "Clube de leitura", vec![NOVEL]);
    share(&db, club, RUI);
    db.execute(
        "INSERT INTO record_list_invitations (key_hash, list_id, expires_at) VALUES (?1, ?2, ?3)",
        ("b".repeat(64), club.0, START + 1_000_000),
    )
    .unwrap();
    let poems = create(&store, RUI, "Poesia", vec![ATLAS]);
    share(&db, poems, LIA);

    let document = store.export(LIA).unwrap().unwrap();
    assert_eq!(
        document["lists"],
        json!([
            {
                "name": "Clube de leitura",
                "owner": "self",
                "sort": "title",
                "created_at": START,
                "changed_at": START,
                "sharees_change": false,
                "entries": [{"instance": 10, "title": "A fictional novel", "added_at": START}],
                "sharees": [{"name": "Rui", "accepted_at": START + 100}],
                "waiting_links": [{"expires_at": START + 1_000_000}],
            },
            {
                "name": "Poesia",
                "owner": "other",
                "owner_name": "Rui",
                "accepted_at": START + 100,
            },
        ])
    );
    assert!(!document.to_string().contains(&"b".repeat(64)));
    // A patron without lists has an empty one.
    assert_eq!(store.export(EVA).unwrap().unwrap()["lists"], json!([]));
}

#[test]
fn merging_moves_lists_shares_and_marks_to_the_patron_kept() {
    let (_dir, store, db) = institution();
    let club = create(&store, LIA, "Clube de leitura", vec![NOVEL]);
    // Rui's list of the same name, and one he shares with Lia.
    let his_club = create(&store, RUI, "CLUBE DE LEITURA", vec![ATLAS]);
    share(&db, club, RUI);
    let poems = create(&store, RUI, "Poesia", Vec::new());
    share(&db, poems, LIA);
    // Eva shares one list with Rui and another with both.
    let atlas = create(&store, EVA, "Atlas", Vec::new());
    share(&db, atlas, RUI);
    added_by(&db, atlas, NOVEL, RUI);
    let maps = create(&store, EVA, "Mapas", Vec::new());
    share(&db, maps, RUI);
    share(&db, maps, LIA);

    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Enrolment(EnrolmentCommand::Merge {
            keeper: LIA,
            cardnumber: "L-6".to_owned(),
            today: jiff::civil::date(2026, 12, 11),
        })),
    );

    let owned = |name: &str| (name.to_owned(), ListStanding::Owner);
    let shared = |name: &str| (name.to_owned(), ListStanding::Sharee);
    assert_eq!(
        lines(&store, LIA),
        [
            owned("Clube de leitura"),
            owned("CLUBE DE LEITURA (2)"),
            owned("Poesia"),
            shared("Atlas"),
            shared("Mapas"),
        ]
    );
    assert_eq!(
        store
            .patron_list(LIA, his_club)
            .unwrap()
            .unwrap()
            .entries
            .len(),
        1
    );
    assert_eq!(adder(&db, atlas, NOVEL), Some(LIA.0));
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM record_list_sharees WHERE patron_id = 6"
        ),
        0
    );
    // Lia owns the lists she shared and shares Eva's once each.
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM record_list_sharees WHERE patron_id = 5"
        ),
        2
    );
    assert!(
        store
            .patron_list(LIA, club)
            .unwrap()
            .unwrap()
            .sharees
            .is_empty()
    );
}
