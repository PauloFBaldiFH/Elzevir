// SPDX-License-Identifier: GPL-3.0-or-later
//! Saved searches are written by `catalog.change_saved_search` alone
//! (docs/specs/catalog/advanced-search.md, items 54 to 56).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::saved_searches::{
    SavedSearch, SavedSearchChange, SavedSearchId, SavedSearchRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::worklist::WorkListReader;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn store(dir: &tempfile::TempDir) -> (ElzevirStore, StaffId) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let WriteOutput::StaffCreated(ana) = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: "x".to_owned(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
        }))
        .unwrap()
        .wait()
        .unwrap()
    else {
        panic!("no account");
    };
    (store, ana)
}

fn change(
    store: &ElzevirStore,
    staff: StaffId,
    change: SavedSearchChange,
) -> Result<SavedSearchId, SavedSearchRefusal> {
    match store.apply(staff, Edit::SavedSearch(change)) {
        Ok(CatalogOutput::SavedSearchChanged(search)) => Ok(search),
        Err(EditFailed::Refused(CatalogRefusal::SavedSearch(refusal))) => Err(refusal),
        other => panic!("unexpected {other:?}"),
    }
}

fn create(
    store: &ElzevirStore,
    staff: StaffId,
    name: &str,
    address: &str,
) -> Result<SavedSearchId, SavedSearchRefusal> {
    change(
        store,
        staff,
        SavedSearchChange::Create {
            name: name.to_owned(),
            address: address.to_owned(),
        },
    )
}

fn saved(id: SavedSearchId, name: &str, address: &str) -> SavedSearch {
    SavedSearch {
        id,
        name: name.to_owned(),
        address: address.to_owned(),
    }
}

#[test]
fn a_saved_search_is_created_renamed_replaced_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (store, ana) = store(&dir);
    let poetry = create(&store, ana, "  Poesia do sul ", "q=&f=genre:Poesia").unwrap();
    let novels = create(&store, ana, "Ávidos romances", "q=mar&sort=title").unwrap();
    assert_eq!(
        store.saved_searches().unwrap(),
        [
            saved(novels, "Ávidos romances", "q=mar&sort=title"),
            saved(poetry, "Poesia do sul", "q=&f=genre:Poesia"),
        ],
        "in name order, the name trimmed"
    );
    change(
        &store,
        ana,
        SavedSearchChange::Replace {
            search: poetry,
            address: "q=&f=genre:Poesia&year_from=1990".to_owned(),
        },
    )
    .unwrap();
    // Renaming to its own name in other letters is not taken.
    change(
        &store,
        ana,
        SavedSearchChange::Rename {
            search: poetry,
            name: "POESIA do sul".to_owned(),
        },
    )
    .unwrap();
    assert_eq!(
        store.saved_searches().unwrap()[1],
        saved(poetry, "POESIA do sul", "q=&f=genre:Poesia&year_from=1990")
    );
    change(&store, ana, SavedSearchChange::Delete { search: novels }).unwrap();
    assert_eq!(store.saved_searches().unwrap().len(), 1);
    // Each change is in the audit log, and none touches a record.
    let (kinds, entities): (i64, i64) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT (SELECT count(*) FROM audit_log WHERE kind = 'catalog.change_saved_search'),
                        (SELECT count(*) FROM audit_entities e
                         JOIN audit_log a ON a.seq = e.audit_seq
                         WHERE a.kind = 'catalog.change_saved_search')",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    assert_eq!((kinds, entities), (5, 0));
}

#[test]
fn a_taken_name_a_bad_address_or_an_unknown_search_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (store, ana) = store(&dir);
    let poetry = create(&store, ana, "Poesia", "q=").unwrap();
    let other = create(&store, ana, "Romances", "q=").unwrap();
    assert_eq!(
        create(&store, ana, "POESIA", "q="),
        Err(SavedSearchRefusal::NameTaken)
    );
    assert_eq!(
        change(
            &store,
            ana,
            SavedSearchChange::Rename {
                search: other,
                name: "poesia".to_owned(),
            },
        ),
        Err(SavedSearchRefusal::NameTaken)
    );
    assert_eq!(
        create(&store, ana, "", "q="),
        Err(SavedSearchRefusal::BadName)
    );
    assert_eq!(
        create(&store, ana, "Longa", &"q".repeat(2_001)),
        Err(SavedSearchRefusal::BadAddress)
    );
    let gone = SavedSearchId(poetry.0 + 100);
    for refused in [
        SavedSearchChange::Delete { search: gone },
        SavedSearchChange::Rename {
            search: gone,
            name: "Outra".to_owned(),
        },
        SavedSearchChange::Replace {
            search: gone,
            address: "q=".to_owned(),
        },
    ] {
        assert_eq!(
            change(&store, ana, refused),
            Err(SavedSearchRefusal::Unknown)
        );
    }
    assert_eq!(store.saved_searches().unwrap().len(), 2);
}
