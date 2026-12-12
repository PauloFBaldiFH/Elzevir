// SPDX-License-Identifier: GPL-3.0-or-later
//! Sharing a patron list through the writer (docs/specs/opac/lists.md, items 22 to 25):
//! links, accepting them, the people who share a list, leaving it and passing it on.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::patron_lists::{
    Invitation, PatronListChange, PatronListCommand, PatronListOutput, PatronListRefusal,
    PatronLists, PatronListsError,
};
use elzevir_app::record_lists::ListId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{
    LINK_SECONDS, ListName, ListRefusal, ListSort, ListStanding, MAX_PATRON_LISTS, MAX_SHAREES,
    MAX_WAITING_LINKS, WhoMayChange,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const OWNER: PatronId = PatronId(5);
const FRIEND: PatronId = PatronId(6);
const OTHER: PatronId = PatronId(7);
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
                    (7, 'L-7', 'Imaginária', 'Eva', 1, 1, '2026-01-01', '2027-01-01');",
    )
    .unwrap();
    (dir, store, db)
}

fn moment(after: i64) -> Timestamp {
    Timestamp::from_second(START + after).unwrap()
}

fn change(
    store: &ElzevirStore,
    patron: PatronId,
    change: PatronListChange,
    after: i64,
) -> Result<PatronListOutput, PatronListsError> {
    store.change_patron_list(PatronListCommand {
        patron,
        change,
        at: moment(after),
    })
}

fn refusal(result: Result<PatronListOutput, PatronListsError>) -> PatronListRefusal {
    match result {
        Err(PatronListsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// A hash of the right shape, different for each `n`.
fn key(n: usize) -> String {
    format!("{n:064x}")
}

fn club(store: &ElzevirStore) -> ListId {
    match change(
        store,
        OWNER,
        PatronListChange::Create {
            name: ListName::parse("Clube de leitura").unwrap(),
            sort: ListSort::Title,
            instances: Vec::new(),
        },
        0,
    )
    .unwrap()
    {
        PatronListOutput::Saved(list) => list,
        other @ PatronListOutput::Deleted(_) => panic!("expected a list, got {other:?}"),
    }
}

fn invite(store: &ElzevirStore, list: ListId, n: usize, after: i64) {
    change(
        store,
        OWNER,
        PatronListChange::Invite {
            list,
            key_hash: key(n),
        },
        after,
    )
    .unwrap();
}

fn accept(
    store: &ElzevirStore,
    patron: PatronId,
    n: usize,
    after: i64,
) -> Result<PatronListOutput, PatronListsError> {
    change(
        store,
        patron,
        PatronListChange::Accept { key_hash: key(n) },
        after,
    )
}

#[test]
fn a_link_shares_the_list_once_with_whoever_accepts_it() {
    let (_dir, store, _db) = institution();
    let list = club(&store);
    invite(&store, list, 1, 10);
    assert_eq!(store.waiting_links(OWNER, list, moment(10)).unwrap(), 1);
    assert_eq!(store.waiting_links(FRIEND, list, moment(10)).unwrap(), 0);
    assert_eq!(
        store.invitation(&key(1), moment(20)).unwrap(),
        Some(Invitation {
            list,
            name: "Clube de leitura".to_owned(),
            owner_name: Some("Lia".to_owned()),
        })
    );
    assert_eq!(store.invitation(&key(2), moment(20)).unwrap(), None);

    // The owner opening their own link is refused, and the link still works.
    assert_eq!(
        refusal(accept(&store, OWNER, 1, 20)),
        PatronListRefusal::OwnList(list)
    );
    assert_eq!(
        accept(&store, FRIEND, 1, 30).unwrap(),
        PatronListOutput::Saved(list)
    );
    let shared = store.patron_list(FRIEND, list).unwrap().unwrap();
    assert_eq!(shared.standing, ListStanding::Sharee);
    assert_eq!(shared.owner_name.as_deref(), Some("Lia"));
    // A link works once.
    assert_eq!(
        refusal(accept(&store, OTHER, 1, 40)),
        PatronListRefusal::LinkGone
    );
    assert_eq!(store.invitation(&key(1), moment(40)).unwrap(), None);
    assert_eq!(store.waiting_links(OWNER, list, moment(40)).unwrap(), 0);

    // A sharee keeps a second link unused for someone else.
    invite(&store, list, 2, 50);
    assert_eq!(
        refusal(accept(&store, FRIEND, 2, 60)),
        PatronListRefusal::AlreadyShared(list)
    );
    assert_eq!(
        accept(&store, OTHER, 2, 70).unwrap(),
        PatronListOutput::Saved(list)
    );
}

#[test]
fn only_the_owner_makes_and_cancels_links() {
    let (_dir, store, db) = institution();
    let list = club(&store);
    db.execute(
        "INSERT INTO record_list_sharees (list_id, patron_id, accepted_at) VALUES (?1, 6, 0)",
        [list.0],
    )
    .unwrap();
    for patron in [FRIEND, OTHER] {
        let expected = if patron == FRIEND {
            PatronListRefusal::OwnerOnly(list)
        } else {
            PatronListRefusal::Unknown(list)
        };
        for asked in [
            PatronListChange::Invite {
                list,
                key_hash: key(1),
            },
            PatronListChange::CancelInvitations { list },
        ] {
            assert_eq!(refusal(change(&store, patron, asked, 0)), expected);
        }
    }
    invite(&store, list, 1, 0);
    invite(&store, list, 2, 0);
    change(
        &store,
        OWNER,
        PatronListChange::CancelInvitations { list },
        5,
    )
    .unwrap();
    assert_eq!(store.waiting_links(OWNER, list, moment(5)).unwrap(), 0);
    assert_eq!(
        refusal(accept(&store, OTHER, 2, 10)),
        PatronListRefusal::LinkGone
    );
}

#[test]
fn a_link_works_fourteen_days_and_a_list_has_twenty_waiting() {
    let (_dir, store, db) = institution();
    let list = club(&store);
    for n in 0..MAX_WAITING_LINKS {
        invite(&store, list, n, 0);
    }
    assert_eq!(
        refusal(change(
            &store,
            OWNER,
            PatronListChange::Invite {
                list,
                key_hash: key(99),
            },
            1,
        )),
        PatronListRefusal::Invalid(ListRefusal::TooManyLinks)
    );
    // A link still works at fourteen days exactly, as Koha's; the second after, it stops.
    assert!(
        store
            .invitation(&key(0), moment(LINK_SECONDS))
            .unwrap()
            .is_some()
    );
    assert_eq!(
        store.invitation(&key(0), moment(LINK_SECONDS + 1)).unwrap(),
        None
    );
    assert_eq!(
        store
            .waiting_links(OWNER, list, moment(LINK_SECONDS + 1))
            .unwrap(),
        0
    );
    assert_eq!(
        refusal(accept(&store, FRIEND, 0, LINK_SECONDS + 1)),
        PatronListRefusal::LinkGone
    );
    accept(&store, FRIEND, 1, LINK_SECONDS).unwrap();
    // Links past their time make room for new ones.
    invite(&store, list, 99, LINK_SECONDS + 1);
    let kept: i64 = db
        .query_row("SELECT count(*) FROM record_list_invitations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn a_list_is_shared_with_at_most_fifty_and_its_links_go_with_it() {
    let (_dir, store, db) = institution();
    let list = club(&store);
    for n in 0..i64::try_from(MAX_SHAREES).unwrap() {
        db.execute(
            "INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
             VALUES (?1, 'S-' || ?1, 'Fictícia', 'Pessoa', 1, 1, '2026-01-01', '2027-01-01')",
            [100 + n],
        )
        .unwrap();
        db.execute(
            "INSERT INTO record_list_sharees (list_id, patron_id, accepted_at) VALUES (?1, ?2, 0)",
            [list.0, 100 + n],
        )
        .unwrap();
    }
    invite(&store, list, 1, 0);
    assert_eq!(
        refusal(accept(&store, FRIEND, 1, 10)),
        PatronListRefusal::Invalid(ListRefusal::TooManySharees)
    );
    change(&store, OWNER, PatronListChange::Delete { list }, 20).unwrap();
    let kept: i64 = db
        .query_row("SELECT count(*) FROM record_list_invitations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(kept, 0);
}

#[test]
fn the_audit_log_keeps_no_key_and_no_list_for_an_accepted_link() {
    let (_dir, store, db) = institution();
    let list = club(&store);
    invite(&store, list, 1, 0);
    accept(&store, FRIEND, 1, 10).unwrap();
    let rows: Vec<serde_json::Value> = db
        .prepare(
            "SELECT command FROM audit_log WHERE kind = 'opac.change_patron_list' ORDER BY seq",
        )
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|row| serde_json::from_str(&row.unwrap()).unwrap())
        .collect();
    assert_eq!(
        rows,
        vec![
            serde_json::json!({"patron": OWNER.0, "list": null, "change": "create"}),
            serde_json::json!({"patron": OWNER.0, "list": list.0, "change": "invite"}),
            serde_json::json!({"patron": FRIEND.0, "list": null, "change": "accept"}),
        ]
    );
}

/// The list shared with Rui and Eva through two links.
fn shared_club(store: &ElzevirStore) -> ListId {
    let list = club(store);
    invite(store, list, 1, 10);
    invite(store, list, 2, 10);
    accept(store, FRIEND, 1, 20).unwrap();
    accept(store, OTHER, 2, 30).unwrap();
    list
}

fn sharee_names(store: &ElzevirStore, patron: PatronId, list: ListId) -> Vec<String> {
    store
        .patron_list(patron, list)
        .unwrap()
        .unwrap()
        .sharees
        .into_iter()
        .map(|sharee| sharee.name.unwrap())
        .collect()
}

#[test]
fn the_owner_sees_who_shares_the_list_and_removes_one() {
    let (_dir, store, _db) = institution();
    let list = shared_club(&store);
    let sharees = store.patron_list(OWNER, list).unwrap().unwrap().sharees;
    assert_eq!(sharee_names(&store, OWNER, list), ["Eva", "Rui"]);
    assert_eq!(sharees[1].patron, FRIEND);
    assert_eq!(sharees[1].accepted_at, moment(20));
    // A sharee does not see the others.
    assert!(sharee_names(&store, FRIEND, list).is_empty());
    let removing = |patron| PatronListChange::RemoveSharee {
        list,
        sharee: patron,
    };
    assert_eq!(
        refusal(change(&store, FRIEND, removing(OTHER), 40)),
        PatronListRefusal::OwnerOnly(list)
    );
    assert_eq!(
        change(&store, OWNER, removing(FRIEND), 40).unwrap(),
        PatronListOutput::Saved(list)
    );
    assert_eq!(store.patron_list(FRIEND, list).unwrap(), None);
    assert_eq!(sharee_names(&store, OWNER, list), ["Eva"]);
    assert_eq!(
        refusal(change(&store, OWNER, removing(FRIEND), 50)),
        PatronListRefusal::NotSharee(FRIEND)
    );
    assert_eq!(
        refusal(change(&store, FRIEND, removing(OTHER), 50)),
        PatronListRefusal::Unknown(list)
    );
}

#[test]
fn a_sharee_leaves_and_the_owner_cannot() {
    let (_dir, store, _db) = institution();
    let list = shared_club(&store);
    let leaving = PatronListChange::Leave { list };
    assert_eq!(
        refusal(change(&store, OWNER, leaving.clone(), 40)),
        PatronListRefusal::OwnerStays(list)
    );
    assert_eq!(
        change(&store, FRIEND, leaving.clone(), 40).unwrap(),
        PatronListOutput::Saved(list)
    );
    assert!(store.patron_lists(FRIEND).unwrap().is_empty());
    assert_eq!(sharee_names(&store, OWNER, list), ["Eva"]);
    // Once out, the list is a stranger's again.
    assert_eq!(
        refusal(change(&store, FRIEND, leaving, 50)),
        PatronListRefusal::Unknown(list)
    );
}

#[test]
fn passing_a_list_on_swaps_the_owner_and_the_sharee() {
    let (_dir, store, db) = institution();
    let list = club(&store);
    invite(&store, list, 1, 10);
    accept(&store, FRIEND, 1, 20).unwrap();
    change(
        &store,
        OWNER,
        PatronListChange::SetWhoMayChange {
            list,
            who: WhoMayChange::OwnerAndSharees,
        },
        25,
    )
    .unwrap();
    invite(&store, list, 2, 30);
    let passing = |to| PatronListChange::Transfer { list, to };
    // Only to a sharee, and only by the owner.
    assert_eq!(
        refusal(change(&store, OWNER, passing(OTHER), 40)),
        PatronListRefusal::NotSharee(OTHER)
    );
    assert_eq!(
        refusal(change(&store, FRIEND, passing(FRIEND), 40)),
        PatronListRefusal::OwnerOnly(list)
    );
    let version: i64 = db
        .query_row(
            "SELECT row_version FROM record_lists WHERE id = ?1",
            [list.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        change(&store, OWNER, passing(FRIEND), 50).unwrap(),
        PatronListOutput::Saved(list)
    );
    let theirs = store.patron_list(FRIEND, list).unwrap().unwrap();
    assert_eq!(theirs.standing, ListStanding::Owner);
    assert_eq!(theirs.who_may_change, WhoMayChange::OwnerAndSharees);
    assert_eq!(theirs.changed_at, moment(50));
    assert_eq!(sharee_names(&store, FRIEND, list), ["Lia"]);
    let former = store.patron_list(OWNER, list).unwrap().unwrap();
    assert_eq!(former.standing, ListStanding::Sharee);
    assert_eq!(former.owner_name.as_deref(), Some("Rui"));
    let after: i64 = db
        .query_row(
            "SELECT row_version FROM record_lists WHERE id = ?1",
            [list.0],
            |row| row.get(0),
        )
        .unwrap();
    assert!(after > version);
    // The former owner's link no longer works.
    assert_eq!(store.waiting_links(FRIEND, list, moment(60)).unwrap(), 0);
    assert_eq!(
        refusal(accept(&store, OTHER, 2, 60)),
        PatronListRefusal::LinkGone
    );
}

#[test]
fn the_new_owner_s_name_rule_and_list_limit_refuse_passing_on() {
    let (_dir, store, db) = institution();
    let list = club(&store);
    invite(&store, list, 1, 10);
    accept(&store, FRIEND, 1, 20).unwrap();
    let passing = PatronListChange::Transfer { list, to: FRIEND };
    db.execute(
        "INSERT INTO record_lists (patron_id, name, sort, created_at, changed_at)
         VALUES (6, 'CLUBE DE LEITURA', 'title', 0, 0)",
        [],
    )
    .unwrap();
    assert_eq!(
        refusal(change(&store, OWNER, passing.clone(), 30)),
        PatronListRefusal::Invalid(ListRefusal::NameTaken)
    );
    // Nothing changed.
    assert_eq!(
        store.patron_list(OWNER, list).unwrap().unwrap().standing,
        ListStanding::Owner
    );
    assert_eq!(sharee_names(&store, OWNER, list), ["Rui"]);

    db.execute("DELETE FROM record_lists WHERE patron_id = 6", [])
        .unwrap();
    for n in 0..MAX_PATRON_LISTS {
        db.execute(
            "INSERT INTO record_lists (patron_id, name, sort, created_at, changed_at)
             VALUES (6, ?1, 'title', 0, 0)",
            [format!("Lista {n}")],
        )
        .unwrap();
    }
    assert_eq!(
        refusal(change(&store, OWNER, passing, 40)),
        PatronListRefusal::Invalid(ListRefusal::TooManyLists)
    );
    assert_eq!(sharee_names(&store, OWNER, list), ["Rui"]);
}
