// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting for good what a deletion has in the bin (record-bin.md, items 42 to 46).

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::record_bin::{Needed, PurgeDeletion, PurgeRefusal, Purged, RestoreRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::EntityKind;
use elzevir_store::CommandFailed;

use crate::block::{delete, deleted, family};
use crate::library::{Answer, Library, at, plain_record, refusal};

/// Sends the command as someone who may only delete for good.
fn purge(library: &Library, login: &str, deletion: i64) -> Answer {
    let staff = library.account(login, &[Permission::PurgeBin]);
    library.run_as(
        staff,
        CatalogCommand::PurgeDeletion(PurgeDeletion { deletion }),
    )
}

fn purged(answer: Answer) -> Purged {
    match answer.unwrap() {
        CatalogOutput::Purged(purged) => purged,
        other => panic!("expected what went for good, got {other:?}"),
    }
}

fn refused(answer: Answer) -> PurgeRefusal {
    match answer.unwrap_err() {
        CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::Purge(refusal))) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// What is left in the bin that could bring anything back.
const LEFT: &str = "SELECT (SELECT count(*) FROM deleted_hubs WHERE image IS NOT NULL)
         + (SELECT count(*) FROM deleted_works WHERE image IS NOT NULL)
         + (SELECT count(*) FROM deleted_instances WHERE image IS NOT NULL OR marcxml <> '')
         + (SELECT count(*) FROM deleted_items WHERE image IS NOT NULL OR statements <> '[]')
         + (SELECT count(*) FROM deleted_instance_files)";

#[test]
fn what_goes_for_good_leaves_only_its_line() {
    let library = Library::new();
    let full = library.full;
    library.write(&format!(
        "INSERT INTO missing_pieces (item_id, piece, missing, since)
         VALUES ({}, 'cards', 2, '2026-11-20');",
        full.item
    ));
    library.delete_full();
    let instance = at(EntityKind::Instance, full.instance);
    let deletion = library.deletion_of(instance);
    assert!(library.number_of("SELECT count(*) FROM deleted_instance_files") > 0);
    let line = "SELECT quote(title) || work_id || deleted_at || deleted_by || audit_seq
                FROM deleted_instances";
    let item = "SELECT group_concat(title || ifnull(barcode, '') || home_branch || deleted_at)
                FROM deleted_items";
    let text = |sql: &str| {
        library
            .connection()
            .query_row(sql, [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    let was = (text(line), text(item));

    let gone = purged(purge(&library, "limpa", deletion));
    assert_eq!(gone.records, []);
    assert!(gone.blocks.contains(&instance));
    assert!(gone.blocks.contains(&at(EntityKind::Item, full.item)));
    assert_eq!(library.number_of(LEFT), 0);
    // What was missing of a kit goes with it (kits.md, item 13).
    assert_eq!(library.number_of("SELECT count(*) FROM missing_pieces"), 0);
    // The histories and the reports still name it.
    assert_eq!((text(line), text(item)), was);
    assert_eq!(
        library.number_of("SELECT count(*) FROM deleted_items WHERE purged_at IS NULL"),
        0
    );

    // It is not in the bin any more, and cannot go twice nor come back.
    assert!(library.store.deletion(deletion).unwrap().is_none());
    assert_eq!(
        refused(purge(&library, "limpa-de-novo", deletion)),
        PurgeRefusal::DeletionGone(deletion)
    );
    assert_eq!(
        refusal(library.try_restore_deletion(deletion, true)),
        RestoreRefusal::DeletionGone(deletion)
    );
    assert_eq!(
        library.refusal(instance),
        RestoreRefusal::NotInBin(instance)
    );
    // Its numbers are not given again.
    library.import(&plain_record("9660106", "Registro seguinte", "FICT-N2"));
    assert_eq!(
        library.number_of(
            "SELECT (SELECT max(id) FROM instances) > (SELECT max(id) FROM deleted_instances)"
        ),
        1
    );
}

#[test]
fn what_another_deletion_needs_waits_for_it() {
    let library = Library::new();
    let family = family(&library);
    // One edition goes first, then the translation, then the rest of the family.
    deleted(delete(&library, family.second, None));
    let edition = library.deletion_of(family.second);
    deleted(delete(&library, family.translation, None));
    let translation = library.deletion_of(family.translation);
    deleted(delete(&library, family.hub, None));
    let rest = library.deletion_of(family.hub);

    let needed = [
        Needed {
            block: family.hub,
            by: family.translation,
            known_as: "Tradução".to_owned(),
            deletion: Some(translation),
        },
        Needed {
            block: family.original,
            by: family.second,
            known_as: "Original, segunda edição".to_owned(),
            deletion: Some(edition),
        },
    ];
    // The page says it before, and the writer says the same.
    assert_eq!(
        library.store.deletion(rest).unwrap().unwrap().needed,
        needed
    );
    let left = library.number_of(LEFT);
    assert_eq!(
        refused(purge(&library, "limpa-1", rest)),
        PurgeRefusal::Needed(needed.to_vec())
    );
    assert_eq!(library.number_of(LEFT), left);

    // Without what needed it, it goes.
    for (login, deletion) in [("limpa-2", edition), ("limpa-3", translation)] {
        purged(purge(&library, login, deletion));
    }
    let gone = purged(purge(&library, "limpa-4", rest));
    assert_eq!(gone.blocks.first(), Some(&family.hub));
    assert_eq!(library.number_of(LEFT), 0);
}

#[test]
fn a_record_still_there_says_which_items_went_for_good() {
    let library = Library::new();
    let full = library.full;
    library.delete(&[full.plain]);
    let item = at(EntityKind::Item, full.plain);
    let code: String = library
        .connection()
        .query_row(
            "SELECT coalesce(barcode, inventory_number, id) FROM deleted_items",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let gone = purged(purge(&library, "limpa", library.deletion_of(item)));
    assert_eq!(gone.blocks, [item]);
    assert_eq!(gone.records, [InstanceId(full.instance)]);
    let history = library
        .store
        .history(at(EntityKind::Instance, full.instance), 1)
        .unwrap();
    assert_eq!(
        history.into_iter().map(entry).next().unwrap().change,
        Change::ItemsPurged(vec![code])
    );
}

#[test]
fn deleting_for_good_has_a_permission_of_its_own() {
    let library = Library::new();
    library.delete_full();
    let deletion = library.deletion_of(at(EntityKind::Instance, library.full.instance));
    let staff = library.account(
        "apaga",
        &[Permission::DeleteRecords, Permission::DeleteItems],
    );
    let left = library.number_of(LEFT);
    match library.run_as(
        staff,
        CatalogCommand::PurgeDeletion(PurgeDeletion { deletion }),
    ) {
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(Permission::PurgeBin))) => {}
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(library.number_of(LEFT), left);
}
