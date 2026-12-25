// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items whose loans are not renewed (docs/specs/circulation/renewal.md, item 9b).

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::item_status::ItemStatusDesk;
use elzevir_app::koha_migration::{KohaNoRenewal, KohaNoRenewalField, KohaStatusesBatch};
use elzevir_app::no_renewal::{NoRenewal, NoRenewalChange, NoRenewalRefusal};
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_domain::catalog::{CollectionId, SublocationId};
use elzevir_domain::renewal::RenewalRefusal;

use super::*;

const NEW_BOOKS: NoRenewal = NoRenewal::Collection(Some(CollectionId(1)));

fn change(library: &Library, items: NoRenewal, renews: bool) -> Result<(), CirculationRefusal> {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeNoRenewal(NoRenewalChange {
            items,
            renews,
        })),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::NoRenewalChanged)) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// Runs SQL in the file, for the places and codes the tests start from.
fn write(dir: &tempfile::TempDir, sql: &str) {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection.execute_batch(sql).unwrap();
}

/// A library with the collection "New books" (1), where the first Item is, and the location
/// "Stacks" (1).
fn with_collection(dir: &tempfile::TempDir) -> Library {
    let library = lending(dir);
    write(
        dir,
        &format!(
            "INSERT INTO sublocations (id, branch_id, name) VALUES (1, {0}, 'Stacks');
             INSERT INTO collections (id, branch_id, name) VALUES (1, {0}, 'New books');
             UPDATE items SET collection_id = 1 WHERE barcode = '0001';",
            library.central.0
        ),
    );
    library
}

fn renew(library: &Library, barcode: &str, override_limit: bool) -> Result<(), RenewRefusal> {
    library
        .renew(barcode, "2026-11-20T10:00:00-03:00", override_limit)
        .map(|_| ())
}

/// A new book is not renewed, not even with the limit override; the other loans are, and
/// so is this one once the library takes the collection out of the list.
#[test]
fn what_the_library_leaves_out_is_not_renewed() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_collection(&dir);
    for barcode in ["0001", "0002"] {
        library
            .lend(barcode, "2026-11-19T09:00:00-03:00", true)
            .unwrap();
    }
    change(&library, NEW_BOOKS, false).unwrap();
    let left_out = Err(RenewRefusal::Refused(RenewalRefusal::LeftOut {
        by: NEW_BOOKS,
    }));
    assert_eq!(renew(&library, "0001", false), left_out);
    assert_eq!(renew(&library, "0001", true), left_out);
    renew(&library, "0002", false).unwrap();
    // The Items without a collection are a condition of their own.
    change(&library, NoRenewal::Collection(None), false).unwrap();
    assert_eq!(
        renew(&library, "0002", false),
        Err(RenewRefusal::Refused(RenewalRefusal::LeftOut {
            by: NoRenewal::Collection(None),
        }))
    );
    change(&library, NEW_BOOKS, true).unwrap();
    renew(&library, "0001", false).unwrap();
}

#[test]
fn the_list_holds_each_condition_once_and_refuses_what_no_item_has() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_collection(&dir);
    let listed = [
        NoRenewal::Location(None),
        NoRenewal::Location(Some(SublocationId(1))),
        NEW_BOOKS,
        NoRenewal::Damaged(1),
        NoRenewal::NotForLoan(-1),
    ];
    for items in listed.iter().chain(&listed).rev() {
        change(&library, *items, false).unwrap();
    }
    assert_eq!(library.store.no_renewals().unwrap(), listed);
    for (items, why) in [
        (NoRenewal::Lost(0), NoRenewalRefusal::BadNumber),
        (
            NoRenewal::Collection(Some(CollectionId(99))),
            NoRenewalRefusal::Unknown,
        ),
        (
            NoRenewal::Location(Some(SublocationId(99))),
            NoRenewalRefusal::Unknown,
        ),
    ] {
        assert_eq!(
            change(&library, items, false),
            Err(CirculationRefusal::NoRenewal(why))
        );
    }
    // Taking out what is not there changes nothing.
    change(&library, NoRenewal::Withdrawn(3), true).unwrap();
    assert_eq!(library.store.no_renewals().unwrap(), listed);
}

/// A collection the list names is in use, though no Item is in it.
#[test]
fn a_collection_the_list_names_is_not_removed() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_collection(&dir);
    write(&dir, "UPDATE items SET collection_id = NULL");
    let remove = || {
        submit(
            &library.store,
            WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::Delete(
                RegistryEntry::Collection(CollectionId(1)),
            ))),
        )
    };
    change(&library, NEW_BOOKS, false).unwrap();
    let named = remove();
    assert!(named.is_err(), "{named:?}");
    change(&library, NEW_BOOKS, true).unwrap();
    remove().unwrap();
}

/// A code of Koha is every record of that code; one the library does not have is counted.
/// Run twice, the list is the same.
#[test]
fn the_switch_brings_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_collection(&dir);
    write(
        &dir,
        &format!(
            "INSERT INTO collections (id, branch_id, name) VALUES (2, {}, 'New books');
             INSERT INTO koha_codes (kind, local_id, code)
                 VALUES (3, 1, 'NEW'), (3, 2, 'NEW');",
            library.annex.0
        ),
    );
    let condition = |field, value: Option<&str>| KohaNoRenewal {
        field,
        value: value.map(str::to_owned),
    };
    let batch = KohaStatusesBatch {
        no_renewals: vec![
            condition(KohaNoRenewalField::Collection, Some("NEW")),
            condition(KohaNoRenewalField::Collection, Some("NULL")),
            condition(KohaNoRenewalField::Location, None),
            condition(KohaNoRenewalField::Damaged, Some("1")),
            condition(KohaNoRenewalField::Damaged, Some("0")),
        ],
        ..KohaStatusesBatch::default()
    };
    for _ in 0..2 {
        let Ok(WriteOutput::Patrons(PatronOutput::KohaStatusesMigrated(done))) = submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::MigrateKohaStatuses(Box::new(batch.clone()))),
        ) else {
            panic!("the list was not migrated");
        };
        assert_eq!((done.no_renewals, done.no_renewals_unknown), (4, 2));
        assert_eq!(
            library.store.no_renewals().unwrap(),
            [
                NoRenewal::Location(None),
                NEW_BOOKS,
                NoRenewal::Collection(Some(CollectionId(2))),
                NoRenewal::Damaged(1),
            ]
        );
    }
}
