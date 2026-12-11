// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's lists written by the switch (docs/specs/opac/lists.md, items 30 to 35), with
//! fictional patrons, records and lists.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{
    KohaList, KohaListBrought, KohaListEntry, KohaListOwner, KohaListShare, KohaListWritten,
};
use elzevir_app::patron_lists::PatronLists;
use elzevir_app::record_lists::{LibraryLists, ListId};
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{ListName, ListSort, ListStanding, WhoMayChange};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// The moment the lists were made, in seconds.
const MADE: i64 = 1_770_000_000;

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    // Koha's patrons 7 (Lia), 8 (Rui) and 9 (anonymized); records 100 and 200.
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires, anonymized_at)
             VALUES (5, 'L-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01', NULL),
                    (6, 'L-6', 'Inventada', 'Rui', 1, 1, '2026-01-01', '2027-01-01', NULL),
                    (7, 'anon-7', '', NULL, 1, 1, '2026-01-01', '2027-01-01',
                     '2026-06-01T00:00:00Z');
         INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (2, '7', 5), (2, '8', 6),
                                                                 (2, '9', 7);
         INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'A fictional atlas');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional novel'),
                                                           (20, 2, 'A fictional atlas');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, '100', 10), (?1, '200', 20)",
        [MatchRule::KohaBiblionumber.code()],
    )
    .unwrap();
    (dir, store, db)
}

fn koha_list(koha_id: u64, owner: KohaListOwner, name: &str) -> KohaList {
    KohaList {
        koha_id,
        owner,
        name: ListName::parse(name).unwrap(),
        sort: ListSort::Author,
        sharees_change: true,
        created_at: Some(MADE),
        changed_at: Some(MADE + 60),
        entries: Vec::new(),
        shares: Vec::new(),
    }
}

fn entry(biblionumber: u64, added_by: Option<u64>) -> KohaListEntry {
    KohaListEntry {
        biblionumber,
        added_at: Some(MADE + 10),
        added_by,
    }
}

fn switch(store: &ElzevirStore, list: KohaList) -> KohaListWritten {
    let answer = store
        .submit(WriteCommand::MigrateKohaList(Box::new(list)))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::KohaListMigrated(written) = answer else {
        panic!("unexpected answer {answer:?}");
    };
    written
}

fn local(db: &rusqlite::Connection, koha_id: u64) -> ListId {
    db.query_row(
        "SELECT local_id FROM koha_keys WHERE kind = 20 AND koha_key = ?1",
        [koha_id.to_string()],
        |row| row.get(0).map(ListId),
    )
    .unwrap()
}

#[test]
fn a_private_list_comes_to_its_owner_with_titles_and_shares() {
    let (_dir, store, db) = institution();
    let mut list = koha_list(3, KohaListOwner::Patron(7), "Clube de leitura");
    list.entries = vec![entry(100, Some(8)), entry(300, None), entry(200, Some(9))];
    list.shares = vec![
        KohaListShare {
            borrowernumber: 8,
            accepted_at: Some(MADE + 30),
        },
        KohaListShare {
            borrowernumber: 9,
            accepted_at: None,
        },
        KohaListShare {
            borrowernumber: 42,
            accepted_at: None,
        },
    ];
    assert_eq!(
        switch(&store, list.clone()),
        KohaListWritten::Brought(KohaListBrought {
            entries: 2,
            records_missing: 1,
            adders_missing: 1,
            shares: 1,
            sharees_missing: 2,
            ..KohaListBrought::default()
        })
    );
    let id = local(&db, 3);
    let lia = store.patron_list(PatronId(5), id).unwrap().unwrap();
    assert_eq!(lia.standing, ListStanding::Owner);
    assert_eq!(lia.sort, ListSort::Author);
    assert_eq!(lia.who_may_change, WhoMayChange::OwnerAndSharees);
    assert_eq!(lia.created_at.as_second(), MADE);
    assert_eq!(lia.changed_at.as_second(), MADE + 60);
    assert_eq!(lia.entries.len(), 2);
    assert_eq!(lia.sharees.len(), 1);
    assert_eq!(lia.sharees[0].accepted_at.as_second(), MADE + 30);
    let adders: Vec<Option<i64>> = db
        .prepare("SELECT added_by FROM record_list_entries WHERE list_id = ?1 ORDER BY instance_id")
        .unwrap()
        .query_map([id.0], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(adders, [Some(6), None]);
    // Switching again leaves it as it is.
    assert_eq!(switch(&store, list), KohaListWritten::Again);
    assert_eq!(store.patron_lists(PatronId(5)).unwrap().len(), 1);
}

#[test]
fn a_public_list_becomes_a_published_library_list() {
    let (_dir, store, db) = institution();
    let mut list = koha_list(1, KohaListOwner::Library, "Novidades");
    list.entries = vec![entry(100, Some(7))];
    assert!(matches!(
        switch(&store, list),
        KohaListWritten::Brought(KohaListBrought { entries: 1, .. })
    ));
    let id = local(&db, 1);
    let published: bool = db
        .query_row(
            "SELECT published AND patron_id IS NULL AND sharees_change = 0 FROM record_lists
             WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .unwrap();
    assert!(published);
    assert!(store.library_list(id).unwrap().is_some());
}

#[test]
fn a_list_without_its_owner_does_not_come() {
    let (_dir, store, db) = institution();
    for borrowernumber in [9, 42] {
        assert_eq!(
            switch(
                &store,
                koha_list(4, KohaListOwner::Patron(borrowernumber), "Poesia")
            ),
            KohaListWritten::OwnerMissing
        );
    }
    let lists: i64 = db
        .query_row("SELECT count(*) FROM record_lists", [], |row| row.get(0))
        .unwrap();
    assert_eq!(lists, 0);
}

#[test]
fn a_name_taken_in_the_account_gets_a_number() {
    let (_dir, store, db) = institution();
    switch(&store, koha_list(3, KohaListOwner::Patron(7), "Poesia"));
    let again = switch(&store, koha_list(5, KohaListOwner::Patron(7), "POESIA"));
    assert!(matches!(
        again,
        KohaListWritten::Brought(KohaListBrought { renamed: true, .. })
    ));
    // Another account, or the library, keeps the name as it is.
    for (koha_id, owner) in [(6, KohaListOwner::Patron(8)), (7, KohaListOwner::Library)] {
        assert!(matches!(
            switch(&store, koha_list(koha_id, owner, "Poesia")),
            KohaListWritten::Brought(KohaListBrought { renamed: false, .. })
        ));
    }
    let name: String = db
        .query_row(
            "SELECT name FROM record_lists WHERE id = ?1",
            [local(&db, 5).0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(name, "POESIA (2)");
}
