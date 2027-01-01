// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's lists through the writer (docs/specs/opac/lists.md, items 1 to 5, 8, 11
//! and 13).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::record_lists::{
    LibraryListChange, LibraryListCommand, LibraryListOutput, LibraryListRefusal, LibraryLists,
    LibraryListsError, ListId,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::{ListName, ListRefusal, ListSort, MAX_ENTRIES};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const CATALOGUER: StaffId = StaffId(1);
const DESK: StaffId = StaffId(2);
const NOVEL: InstanceId = InstanceId(10);
const ATLAS: InstanceId = InstanceId(20);
const POEMS: InstanceId = InstanceId(30);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_accounts (id, login, password_hash) VALUES (2, 'bia', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'public_lists'),
                                             (2, 'staff_interface'), (2, 'cataloguing');
         INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'A fictional atlas'),
                                             (3, 'Fictional poems');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional novel'),
                                                          (20, 2, 'A fictional atlas'),
                                                          (30, 3, 'Fictional poems');",
    )
    .unwrap();
    assert_eq!(Permission::PublicLists.as_str(), "public_lists");
    (dir, store, db)
}

fn second(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_000_000 + seconds).unwrap()
}

fn change_at(
    store: &ElzevirStore,
    actor: StaffId,
    change: LibraryListChange,
    at: i64,
) -> Result<LibraryListOutput, LibraryListsError> {
    store.change_library_list(
        actor,
        LibraryListCommand {
            change,
            at: second(at),
        },
    )
}

fn name(text: &str) -> ListName {
    ListName::parse(text).unwrap()
}

fn create(store: &ElzevirStore, text: &str, instances: Vec<InstanceId>) -> ListId {
    let created = change_at(
        store,
        CATALOGUER,
        LibraryListChange::Create {
            name: name(text),
            sort: ListSort::Title,
            instances,
        },
        0,
    );
    match created.unwrap() {
        LibraryListOutput::Saved(list) => list,
        other @ LibraryListOutput::Deleted(_) => {
            panic!("a new list answers its number, not {other:?}")
        }
    }
}

fn entries(store: &ElzevirStore, list: ListId) -> Vec<InstanceId> {
    store
        .library_list(list)
        .unwrap()
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.instance)
        .collect()
}

fn refusal(result: Result<LibraryListOutput, LibraryListsError>) -> LibraryListRefusal {
    match result {
        Err(LibraryListsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_new_list_is_not_published_and_shows_the_one_added_last_first() {
    let (_dir, store, _db) = institution();
    let list = create(&store, "Novidades de dezembro", vec![NOVEL, ATLAS]);
    change_at(
        &store,
        CATALOGUER,
        LibraryListChange::Add {
            list,
            instances: vec![POEMS, NOVEL],
        },
        60,
    )
    .unwrap();
    let stored = store.library_list(list).unwrap().unwrap();
    assert_eq!(stored.name, "Novidades de dezembro");
    assert_eq!(stored.sort, ListSort::Title);
    assert!(!stored.published);
    assert_eq!(stored.created_at, second(0));
    assert_eq!(stored.changed_at, second(60));
    assert_eq!(entries(&store, list), [POEMS, ATLAS, NOVEL]);
    assert_eq!(stored.entries.first().unwrap().added_at, second(60));
}

#[test]
fn adding_only_what_the_list_holds_changes_nothing() {
    let (_dir, store, db) = institution();
    let list = create(&store, "Clássicos", vec![NOVEL]);
    let version = |db: &rusqlite::Connection| -> i64 {
        db.query_row(
            "SELECT row_version FROM record_lists WHERE id = ?1",
            [list.0],
            |row| row.get(0),
        )
        .unwrap()
    };
    let before = version(&db);
    change_at(
        &store,
        CATALOGUER,
        LibraryListChange::Add {
            list,
            instances: vec![NOVEL, NOVEL],
        },
        90,
    )
    .unwrap();
    assert_eq!(version(&db), before);
    let stored = store.library_list(list).unwrap().unwrap();
    assert_eq!(stored.changed_at, second(0));
    assert_eq!(entries(&store, list), [NOVEL]);
}

#[test]
fn rename_sort_publish_remove_and_delete() {
    let (_dir, store, db) = institution();
    let list = create(&store, "Rascunho", vec![NOVEL, ATLAS]);
    for change in [
        LibraryListChange::Rename {
            list,
            name: name("Leituras de verão"),
            read: None,
        },
        LibraryListChange::SetSort {
            list,
            sort: ListSort::DateAdded,
            read: None,
        },
        LibraryListChange::Publish {
            list,
            published: true,
        },
        LibraryListChange::Remove {
            list,
            instances: vec![ATLAS, POEMS],
        },
    ] {
        change_at(&store, CATALOGUER, change, 30).unwrap();
    }
    let lines = store.library_lists().unwrap();
    assert_eq!(lines.len(), 1);
    let line = lines.first().unwrap();
    assert_eq!(
        (
            line.id,
            line.name.as_str(),
            line.sort,
            line.published,
            line.entries
        ),
        (list, "Leituras de verão", ListSort::DateAdded, true, 1)
    );
    assert_eq!(entries(&store, list), [NOVEL]);
    assert_eq!(
        change_at(&store, CATALOGUER, LibraryListChange::Delete { list }, 40).unwrap(),
        LibraryListOutput::Deleted(list)
    );
    assert!(store.library_list(list).unwrap().is_none());
    let left: i64 = db
        .query_row("SELECT count(*) FROM record_list_entries", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0, "the entries go with the list");
    let records: i64 = db
        .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
        .unwrap();
    assert_eq!(records, 3, "the records stay in the catalog");
}

#[test]
fn names_are_unique_among_library_lists_without_regard_to_case() {
    let (_dir, store, _db) = institution();
    let first = create(&store, "Ação educativa", vec![]);
    let second_list = create(&store, "Outra", vec![]);
    assert_eq!(
        refusal(change_at(
            &store,
            CATALOGUER,
            LibraryListChange::Create {
                name: name("AÇÃO EDUCATIVA"),
                sort: ListSort::Author,
                instances: vec![],
            },
            0,
        )),
        LibraryListRefusal::Invalid(ListRefusal::NameTaken)
    );
    assert_eq!(
        refusal(change_at(
            &store,
            CATALOGUER,
            LibraryListChange::Rename {
                list: second_list,
                name: name("ação educativa"),
                read: None
            },
            0,
        )),
        LibraryListRefusal::Invalid(ListRefusal::NameTaken)
    );
    change_at(
        &store,
        CATALOGUER,
        LibraryListChange::Rename {
            list: first,
            name: name("AÇÃO EDUCATIVA"),
            read: None,
        },
        0,
    )
    .unwrap();
    assert_eq!(
        store.library_list(first).unwrap().unwrap().name,
        "AÇÃO EDUCATIVA",
        "a list may change the case of its own name"
    );
}

#[test]
fn an_unknown_record_or_list_refuses_the_whole_change() {
    let (_dir, store, _db) = institution();
    let list = create(&store, "Atlas", vec![ATLAS]);
    assert_eq!(
        refusal(change_at(
            &store,
            CATALOGUER,
            LibraryListChange::Add {
                list,
                instances: vec![NOVEL, InstanceId(99)],
            },
            0,
        )),
        LibraryListRefusal::UnknownInstance(InstanceId(99))
    );
    assert_eq!(entries(&store, list), [ATLAS]);
    assert_eq!(
        refusal(change_at(
            &store,
            CATALOGUER,
            LibraryListChange::Delete { list: ListId(77) },
            0,
        )),
        LibraryListRefusal::Unknown(ListId(77))
    );
}

#[test]
fn a_patron_list_is_not_a_library_list() {
    let (_dir, store, db) = institution();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             VALUES (5, 'L-5', 'Silva', 1, 1, '2026-01-01', '2027-01-01');
         INSERT INTO record_lists (id, patron_id, name, sort, created_at, changed_at)
             VALUES (40, 5, 'Minha lista', 'title', 0, 0);",
    )
    .unwrap();
    assert!(store.library_list(ListId(40)).unwrap().is_none());
    assert!(store.library_lists().unwrap().is_empty());
    assert_eq!(
        refusal(change_at(
            &store,
            CATALOGUER,
            LibraryListChange::Publish {
                list: ListId(40),
                published: true,
            },
            0,
        )),
        LibraryListRefusal::Unknown(ListId(40))
    );
    assert!(
        db.execute("UPDATE record_lists SET published = 1 WHERE id = 40", [])
            .is_err(),
        "only library lists are published"
    );
    let library = create(&store, "Minha lista", vec![]);
    assert_ne!(
        library,
        ListId(40),
        "patron names do not take library names"
    );
}

#[test]
fn a_list_holds_at_most_five_thousand_records() {
    let (_dir, store, db) = institution();
    let list = create(&store, "Grande", vec![]);
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5001)
         INSERT INTO instances (id, work_id, title) SELECT 1000 + i, 1, 'Fictional copy' FROM n;",
    )
    .unwrap();
    db.execute(
        "INSERT INTO record_list_entries (list_id, instance_id, added_at)
         SELECT ?1, id, 0 FROM instances WHERE id > 1000 AND id <= ?2",
        [list.0, 1000 + i64::try_from(MAX_ENTRIES).unwrap() - 1],
    )
    .unwrap();
    change_at(
        &store,
        CATALOGUER,
        LibraryListChange::Add {
            list,
            instances: vec![NOVEL, InstanceId(1001)],
        },
        0,
    )
    .unwrap();
    assert_eq!(
        refusal(change_at(
            &store,
            CATALOGUER,
            LibraryListChange::Add {
                list,
                instances: vec![ATLAS],
            },
            0,
        )),
        LibraryListRefusal::Invalid(ListRefusal::TooManyEntries)
    );
}

#[test]
fn deleting_a_record_deletes_its_entries() {
    let (_dir, store, db) = institution();
    let list = create(&store, "Atlas e romance", vec![NOVEL, ATLAS]);
    db.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM instances WHERE id = 20;")
        .unwrap();
    assert_eq!(entries(&store, list), [NOVEL]);
}

#[test]
fn library_lists_need_their_permission_and_are_logged_with_who_changed_them() {
    let (_dir, store, db) = institution();
    let command = LibraryListCommand {
        change: LibraryListChange::Create {
            name: name("Da catalogação"),
            sort: ListSort::Title,
            instances: vec![NOVEL],
        },
        at: second(0),
    };
    assert_eq!(
        store
            .submit_as(DESK.0, WriteCommand::LibraryLists(command.clone()))
            .unwrap()
            .wait(),
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::PublicLists
        )))
    );
    store.change_library_list(CATALOGUER, command).unwrap();
    let (actor, payload): (i64, String) = db
        .query_row(
            "SELECT actor, command FROM audit_log WHERE kind = 'catalog.change_library_list'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(actor, CATALOGUER.0);
    let payload: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(
        payload["LibraryLists"]["change"]["Create"]["name"],
        "Da catalogação"
    );
    let version: i64 = db
        .query_row(
            "SELECT row_version FROM instances WHERE id = 10",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(version, 1, "a list does not change its records");
}
