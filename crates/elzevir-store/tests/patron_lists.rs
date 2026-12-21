// SPDX-License-Identifier: GPL-3.0-or-later
//! Patrons' own lists through the writer (docs/specs/opac/lists.md, items 2, 4 and 15 to
//! 20).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::patron_lists::{
    PatronListChange, PatronListCommand, PatronListOutput, PatronListRefusal, PatronLists,
    PatronListsError,
};
use elzevir_app::record_lists::ListId;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{
    ListName, ListRefusal, ListSort, ListStanding, MAX_PATRON_LISTS, WhoMayChange,
};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const OWNER: PatronId = PatronId(5);
const FRIEND: PatronId = PatronId(6);
const STRANGER: PatronId = PatronId(7);
const NOVEL: InstanceId = InstanceId(10);
const ATLAS: InstanceId = InstanceId(20);
const HIDDEN: InstanceId = InstanceId(30);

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
         INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'edit_patrons'),
                                             (1, 'public_lists');
         INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'A fictional atlas'),
                                             (3, 'Fictional poems');
         INSERT INTO instances (id, work_id, title, opac_hidden)
             VALUES (10, 1, 'A fictional novel', 0), (20, 2, 'A fictional atlas', 0),
                    (30, 3, 'Fictional poems', 1);",
    )
    .unwrap();
    (dir, store, db)
}

fn change(
    store: &ElzevirStore,
    patron: PatronId,
    change: PatronListChange,
    at: i64,
) -> Result<PatronListOutput, PatronListsError> {
    store.change_patron_list(PatronListCommand {
        patron,
        change,
        at: Timestamp::from_second(1_796_000_000 + at).unwrap(),
    })
}

fn name(text: &str) -> ListName {
    ListName::parse(text).unwrap()
}

fn create(
    store: &ElzevirStore,
    patron: PatronId,
    text: &str,
    instances: Vec<InstanceId>,
) -> ListId {
    let created = change(
        store,
        patron,
        PatronListChange::Create {
            name: name(text),
            sort: ListSort::Title,
            instances,
        },
        0,
    );
    match created.unwrap() {
        PatronListOutput::Saved(list) => list,
        other @ PatronListOutput::Deleted(_) => panic!("expected a saved list, got {other:?}"),
    }
}

fn refusal(result: Result<PatronListOutput, PatronListsError>) -> PatronListRefusal {
    match result {
        Err(PatronListsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn share(db: &rusqlite::Connection, list: ListId, patron: PatronId) {
    // Sharing arrives with part b3; until then the share is written here.
    db.execute(
        "INSERT INTO record_list_sharees (list_id, patron_id, accepted_at) VALUES (?1, ?2, 0)",
        [list.0, patron.0],
    )
    .unwrap();
}

fn instances(store: &ElzevirStore, patron: PatronId, list: ListId) -> Vec<InstanceId> {
    let list = store.patron_list(patron, list).unwrap().unwrap();
    list.entries.iter().map(|entry| entry.instance).collect()
}

#[test]
fn a_patron_keeps_lists_of_their_own_named_once_without_regard_to_case() {
    let (_dir, store, db) = institution();
    let list = create(&store, OWNER, "Para as férias", vec![NOVEL, ATLAS, NOVEL]);
    let read = store.patron_list(OWNER, list).unwrap().unwrap();
    assert_eq!(read.name, "Para as férias");
    assert_eq!(read.standing, ListStanding::Owner);
    assert_eq!(read.who_may_change, WhoMayChange::OnlyOwner);
    assert_eq!(read.owner_name, None);
    assert_eq!(instances(&store, OWNER, list).len(), 2);
    let added_by: Vec<i64> = db
        .prepare("SELECT added_by FROM record_list_entries WHERE list_id = ?1")
        .unwrap()
        .query_map([list.0], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(added_by, vec![OWNER.0, OWNER.0]);
    let again = PatronListChange::Create {
        name: name("PARA AS FÉRIAS"),
        sort: ListSort::Author,
        instances: vec![],
    };
    assert_eq!(
        refusal(change(&store, OWNER, again.clone(), 1)),
        PatronListRefusal::Invalid(ListRefusal::NameTaken)
    );
    assert!(
        change(&store, FRIEND, again, 1).is_ok(),
        "another patron's names are their own"
    );
    let library: i64 = db
        .query_row(
            "SELECT count(*) FROM record_lists WHERE patron_id IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(library, 0);
}

#[test]
fn the_owner_renames_sorts_chooses_who_may_change_and_deletes() {
    let (_dir, store, db) = institution();
    let list = create(&store, OWNER, "Leituras", vec![NOVEL]);
    let other = create(&store, OWNER, "Outras", vec![]);
    share(&db, list, FRIEND);
    assert_eq!(
        refusal(change(
            &store,
            OWNER,
            PatronListChange::Rename {
                list,
                name: name(" outras "),
            },
            1,
        )),
        PatronListRefusal::Invalid(ListRefusal::NameTaken)
    );
    for step in [
        PatronListChange::Rename {
            list,
            name: name("leituras"),
        },
        PatronListChange::SetSort {
            list,
            sort: ListSort::DateAdded,
        },
        PatronListChange::SetWhoMayChange {
            list,
            who: WhoMayChange::OwnerAndSharees,
        },
    ] {
        assert_eq!(
            change(&store, OWNER, step, 1).unwrap(),
            PatronListOutput::Saved(list)
        );
    }
    let read = store.patron_list(OWNER, list).unwrap().unwrap();
    assert_eq!(
        (read.name.as_str(), read.sort, read.who_may_change),
        (
            "leituras",
            ListSort::DateAdded,
            WhoMayChange::OwnerAndSharees
        )
    );
    assert_eq!(
        change(&store, OWNER, PatronListChange::Delete { list }, 2).unwrap(),
        PatronListOutput::Deleted(list)
    );
    assert!(store.patron_list(OWNER, list).unwrap().is_none());
    let left: (i64, i64) = db
        .query_row(
            "SELECT (SELECT count(*) FROM record_list_entries),
                    (SELECT count(*) FROM record_list_sharees)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(left, (0, 0), "entries and shares go with the list");
    assert!(store.patron_list(OWNER, other).unwrap().is_some());
}

#[test]
fn a_stranger_is_told_nothing_and_a_library_list_is_no_patron_list() {
    let (_dir, store, db) = institution();
    let list = create(&store, OWNER, "Só minha", vec![NOVEL]);
    db.execute_batch(
        "INSERT INTO record_lists (id, name, sort, created_at, changed_at)
             VALUES (90, 'Da biblioteca', 'title', 0, 0);",
    )
    .unwrap();
    assert!(store.patron_list(STRANGER, list).unwrap().is_none());
    assert!(store.patron_lists(STRANGER).unwrap().is_empty());
    assert!(store.patron_list(OWNER, ListId(90)).unwrap().is_none());
    for target in [list, ListId(90), ListId(404)] {
        for step in [
            PatronListChange::Add {
                list: target,
                instances: vec![ATLAS],
            },
            PatronListChange::Remove {
                list: target,
                instances: vec![NOVEL],
            },
            PatronListChange::Rename {
                list: target,
                name: name("Minha agora"),
            },
            PatronListChange::Delete { list: target },
        ] {
            assert_eq!(
                refusal(change(&store, STRANGER, step, 1)),
                PatronListRefusal::Unknown(target)
            );
        }
    }
    assert_eq!(instances(&store, OWNER, list), vec![NOVEL]);
}

#[test]
fn a_sharee_sees_the_list_and_changes_titles_only_when_the_owner_lets_them() {
    let (_dir, store, db) = institution();
    let list = create(&store, OWNER, "Clube de leitura", vec![NOVEL]);
    share(&db, list, FRIEND);
    let seen = store.patron_list(FRIEND, list).unwrap().unwrap();
    assert_eq!(seen.standing, ListStanding::Sharee);
    assert_eq!(seen.owner_name.as_deref(), Some("Lia"));
    let add = PatronListChange::Add {
        list,
        instances: vec![ATLAS],
    };
    assert_eq!(
        refusal(change(&store, FRIEND, add.clone(), 1)),
        PatronListRefusal::OwnerOnly(list)
    );
    change(
        &store,
        OWNER,
        PatronListChange::SetWhoMayChange {
            list,
            who: WhoMayChange::OwnerAndSharees,
        },
        1,
    )
    .unwrap();
    change(&store, FRIEND, add, 2).unwrap();
    let added_by: i64 = db
        .query_row(
            "SELECT added_by FROM record_list_entries WHERE instance_id = ?1",
            [ATLAS.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(added_by, FRIEND.0);
    change(
        &store,
        FRIEND,
        PatronListChange::Remove {
            list,
            instances: vec![NOVEL],
        },
        3,
    )
    .unwrap();
    assert_eq!(instances(&store, OWNER, list), vec![ATLAS]);
    for step in [
        PatronListChange::Rename {
            list,
            name: name("Do Rui"),
        },
        PatronListChange::SetSort {
            list,
            sort: ListSort::Author,
        },
        PatronListChange::SetWhoMayChange {
            list,
            who: WhoMayChange::OnlyOwner,
        },
        PatronListChange::Delete { list },
    ] {
        assert_eq!(
            refusal(change(&store, FRIEND, step, 4)),
            PatronListRefusal::OwnerOnly(list)
        );
    }
}

#[test]
fn my_lists_come_before_shared_ones_and_shared_names_count_as_taken() {
    let (_dir, store, db) = institution();
    let shared = create(&store, OWNER, "Férias", vec![NOVEL, ATLAS]);
    share(&db, shared, FRIEND);
    let mine_b = create(&store, FRIEND, "bairro", vec![]);
    let mine_a = create(&store, FRIEND, "Autores", vec![NOVEL]);
    let lines = store.patron_lists(FRIEND).unwrap();
    let seen: Vec<_> = lines
        .iter()
        .map(|line| {
            (
                line.id,
                line.standing,
                line.owner_name.as_deref(),
                line.entries,
            )
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            (mine_a, ListStanding::Owner, None, 1),
            (mine_b, ListStanding::Owner, None, 0),
            (shared, ListStanding::Sharee, Some("Lia"), 2),
        ]
    );
    assert_eq!(
        refusal(change(
            &store,
            FRIEND,
            PatronListChange::Create {
                name: name("FÉRIAS"),
                sort: ListSort::Title,
                instances: vec![],
            },
            1,
        )),
        PatronListRefusal::Invalid(ListRefusal::NameTaken)
    );
}

#[test]
fn a_record_hidden_from_the_opac_or_unknown_is_refused_whole() {
    let (_dir, store, _db) = institution();
    let list = create(&store, OWNER, "Leituras", vec![]);
    for missing in [HIDDEN, InstanceId(404)] {
        assert_eq!(
            refusal(change(
                &store,
                OWNER,
                PatronListChange::Add {
                    list,
                    instances: vec![NOVEL, missing],
                },
                1,
            )),
            PatronListRefusal::UnknownInstance(missing)
        );
        assert_eq!(
            refusal(change(
                &store,
                OWNER,
                PatronListChange::Create {
                    name: name("Outra"),
                    sort: ListSort::Title,
                    instances: vec![missing],
                },
                1,
            )),
            PatronListRefusal::UnknownInstance(missing)
        );
    }
    assert!(instances(&store, OWNER, list).is_empty());
    assert_eq!(store.patron_lists(OWNER).unwrap().len(), 1);
}

#[test]
fn a_patron_owns_at_most_a_hundred_lists() {
    let (_dir, store, db) = institution();
    for number in 1..MAX_PATRON_LISTS {
        db.execute(
            "INSERT INTO record_lists (patron_id, name, sort, created_at, changed_at)
             VALUES (5, ?1, 'title', 0, 0)",
            [format!("Lista {number}")],
        )
        .unwrap();
    }
    create(&store, OWNER, "A centésima", vec![]);
    assert_eq!(
        refusal(change(
            &store,
            OWNER,
            PatronListChange::Create {
                name: name("Uma a mais"),
                sort: ListSort::Title,
                instances: vec![],
            },
            1,
        )),
        PatronListRefusal::Invalid(ListRefusal::TooManyLists)
    );
    create(&store, FRIEND, "Uma a mais", vec![]);
}

#[test]
fn the_audit_log_keeps_no_name_and_no_record_and_staff_cannot_send_the_command() {
    let (_dir, store, db) = institution();
    let list = create(&store, OWNER, "Assunto delicado", vec![NOVEL]);
    change(
        &store,
        OWNER,
        PatronListChange::Add {
            list,
            instances: vec![ATLAS],
        },
        1,
    )
    .unwrap();
    let rows: Vec<(Option<i64>, String)> = db
        .prepare("SELECT actor, command FROM audit_log WHERE kind = 'opac.change_patron_list'")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 2);
    for (actor, command) in &rows {
        assert_eq!(*actor, None, "a patron's own command has no staff actor");
        assert!(!command.contains("Assunto"), "{command}");
        assert!(!command.contains(&NOVEL.0.to_string()), "{command}");
        assert!(!command.contains(&ATLAS.0.to_string()), "{command}");
    }
    let added: serde_json::Value = serde_json::from_str(&rows[1].1).unwrap();
    assert_eq!(
        added,
        serde_json::json!({"patron": OWNER.0, "list": list.0, "change": "add"})
    );
    let sent = store
        .submit_as(
            1,
            WriteCommand::PatronLists(PatronListCommand {
                patron: OWNER,
                change: PatronListChange::Delete { list },
                at: Timestamp::UNIX_EPOCH,
            }),
        )
        .unwrap()
        .wait();
    assert!(matches!(
        sent,
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::EditPatrons
        )))
    ));
    assert!(store.patron_list(OWNER, list).unwrap().is_some());
}
