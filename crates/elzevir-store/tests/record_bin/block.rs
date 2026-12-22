// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a block with everything under it: the preview, what stands in the way, the
//! blocks left empty above, and two people at once (record-bin.md, section 5).

use elzevir_app::block_deletion::{
    BlockDeletion, DeletedBlock, DeletionPreview, DeletionRefusal, Emptied, EmptiedAbove, KeptFor,
    MAX_DELETION, Neighbor,
};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::item_deletion::DeleteRefusal;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_store::CommandFailed;

use crate::library::{Answer, Library, at, plain_record};

/// The numbers of the family: a Hub with an original of two editions and its translation.
pub(crate) struct Family {
    pub(crate) hub: EntityRef,
    pub(crate) original: EntityRef,
    pub(crate) translation: EntityRef,
    pub(crate) first: EntityRef,
    pub(crate) second: EntityRef,
    pub(crate) translated: EntityRef,
}

/// A family whose translation relates to its original, and which nothing outside names. The
/// second edition has no Item.
pub(crate) fn family(library: &Library) -> Family {
    for (number, title, barcode) in [
        ("9670001", "Original", "FICT-O1"),
        ("9670002", "Original, segunda edição", "FICT-O2"),
        ("9670003", "Tradução", "FICT-T1"),
    ] {
        library.import(&plain_record(number, title, barcode));
    }
    library.write(
        "INSERT INTO hubs (id, title, sort_key)
             VALUES (90, 'Família fictícia', 'familia ficticia');
         UPDATE works SET hub_id = 90 WHERE title IN ('Original', 'Tradução');
         UPDATE instances SET work_id = (SELECT id FROM works WHERE title = 'Original')
             WHERE title = 'Original, segunda edição';
         DELETE FROM works WHERE title = 'Original, segunda edição';
         DELETE FROM items WHERE barcode = 'FICT-O2';
         INSERT INTO work_relations (work_id, position, kind, related_work_id)
             SELECT t.id, 0, 1, o.id FROM works t, works o
             WHERE t.title = 'Tradução' AND o.title = 'Original';
         INSERT INTO saved_list_families (list_id, head, added) VALUES (1, 'h90', 1);
         INSERT INTO record_list_entries (list_id, instance_id, added_at)
             SELECT 1, id, 1 FROM instances WHERE title = 'Tradução';",
    );
    let number = |table: &str, title: &str| {
        library.number_of(&format!("SELECT id FROM {table} WHERE title = '{title}'"))
    };
    Family {
        hub: at(EntityKind::Hub, 90),
        original: at(EntityKind::Work, number("works", "Original")),
        translation: at(EntityKind::Work, number("works", "Tradução")),
        first: at(EntityKind::Instance, number("instances", "Original")),
        second: at(
            EntityKind::Instance,
            number("instances", "Original, segunda edição"),
        ),
        translated: at(EntityKind::Instance, number("instances", "Tradução")),
    }
}

fn preview(library: &Library, block: EntityRef) -> DeletionPreview {
    library.store.deletion_preview(block).unwrap().unwrap()
}

/// The command the screen sends after `preview`.
fn command(preview: &DeletionPreview, emptied: Option<EmptiedAbove>) -> CatalogCommand {
    CatalogCommand::DeleteBlock(BlockDeletion {
        block: preview.block,
        read: preview.read.clone(),
        with_items: preview.items > 0,
        emptied,
    })
}

/// Reads the preview of `block` and deletes it.
pub(crate) fn delete(library: &Library, block: EntityRef, emptied: Option<EmptiedAbove>) -> Answer {
    library.run(command(&preview(library, block), emptied))
}

pub(crate) fn deleted(answer: Answer) -> DeletedBlock {
    match answer {
        Ok(CatalogOutput::BlockDeleted(deleted)) => deleted,
        other => panic!("expected the deletion, got {other:?}"),
    }
}

fn refused(answer: Answer) -> DeletionRefusal {
    match answer {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::Deletion(refusal)))) => {
            refusal
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// The reasons of the obstacles, each with the number of the block it keeps.
fn reasons(preview: &DeletionPreview) -> Vec<(i64, &'static str)> {
    preview
        .obstacles
        .iter()
        .map(|obstacle| (obstacle.block.id, obstacle.why.name()))
        .collect()
}

/// How many blocks and Items are in the catalog, and how many in the bin.
fn sizes(library: &Library) -> (i64, i64) {
    let total = |prefix: &str| {
        library.number_of(&format!(
            "SELECT (SELECT count(*) FROM {prefix}hubs) + (SELECT count(*) FROM {prefix}works)
                  + (SELECT count(*) FROM {prefix}instances)
                  + (SELECT count(*) FROM {prefix}items)"
        ))
    };
    (total(""), total("deleted_"))
}

#[test]
fn a_family_goes_whole_and_its_own_links_do_not_keep_it() {
    let library = Library::new();
    let family = family(&library);
    // The translation is also a part of the second edition.
    library.write(
        "INSERT INTO instance_hosts (part_id, entry, host_id)
             SELECT t.id, 9, o.id FROM instances t, instances o
             WHERE t.title = 'Tradução' AND o.title = 'Original, segunda edição';",
    );
    let before = sizes(&library);
    let read = preview(&library, family.hub);
    assert_eq!(read.title, "Família fictícia");
    assert_eq!(
        (
            read.count(EntityKind::Work),
            read.count(EntityKind::Instance),
            read.count(EntityKind::Item),
        ),
        (2, 3, 2)
    );
    assert_eq!((read.holds, read.lists), (0, 2));
    assert_eq!(reasons(&read), []);
    assert_eq!(read.emptied, []);

    let gone = deleted(library.run(command(&read, None)));
    assert_eq!(gone.hub, Some(HubId(90)));
    assert_eq!(gone.works.len(), 2);
    assert_eq!(gone.instances.len(), 3);
    assert_eq!(gone.items.len(), 2);
    assert_eq!(gone.above, None);
    assert_eq!(sizes(&library), (before.0 - 8, before.1 + 8));
    // One deletion (item 7).
    assert_eq!(
        library.number_of(
            "SELECT count(DISTINCT audit_seq) FROM (
                 SELECT audit_seq FROM deleted_hubs UNION ALL
                 SELECT audit_seq FROM deleted_works UNION ALL
                 SELECT audit_seq FROM deleted_instances UNION ALL
                 SELECT audit_seq FROM deleted_items)"
        ),
        1
    );
    // Alone, the original is kept by its translation, which names it from outside.
    let library = Library::new();
    let family = self::family(&library);
    assert_eq!(
        preview(&library, family.original).obstacles[0].why,
        KeptFor::Linked(Neighbor {
            block: family.translation,
            title: "Tradução".to_owned(),
        })
    );
    assert_eq!(reasons(&preview(&library, family.translation)), []);
}

#[test]
fn the_person_says_what_becomes_of_the_blocks_left_empty() {
    let library = Library::new();
    let family = family(&library);
    // Another edition is left, so nothing is asked and the Work stays above.
    let read = preview(&library, family.second);
    assert_eq!(read.emptied, []);
    let gone = deleted(library.run(command(&read, None)));
    assert_eq!(gone.above, Some(family.original));

    // The last edition of the original: the translation names the Work, which cannot go.
    let read = preview(&library, family.first);
    let kept = Emptied {
        block: family.original,
        title: "Original".to_owned(),
        kept_by: Some(Neighbor {
            block: family.translation,
            title: "Tradução".to_owned(),
        }),
    };
    assert_eq!(read.emptied, std::slice::from_ref(&kept));
    let before = sizes(&library);
    assert_eq!(
        refused(library.run(command(&read, None))),
        DeletionRefusal::Changed(family.first)
    );
    assert_eq!(
        refused(library.run(command(&read, Some(EmptiedAbove::Work)))),
        DeletionRefusal::EmptiedKept(kept)
    );
    assert_eq!(sizes(&library), before);
    let gone = deleted(library.run(command(&read, Some(EmptiedAbove::Stay))));
    assert_eq!((gone.works, gone.above), (vec![], Some(family.original)));

    // The Hub has another Work, so only the Work of the translation is asked about.
    let read = preview(&library, family.translated);
    assert_eq!(read.emptied.len(), 1);
    let gone = deleted(library.run(command(&read, Some(EmptiedAbove::Work))));
    assert_eq!(gone.works, [WorkId(family.translation.id)]);
    assert_eq!(gone.above, Some(family.hub));

    // The empty Work is the last of the Hub, and both go from the Work's own block.
    let read = preview(&library, family.original);
    assert_eq!((read.size(), read.emptied.len()), (1, 1));
    let gone = deleted(library.run(command(&read, Some(EmptiedAbove::Hub))));
    assert_eq!((gone.hub, gone.above), (Some(HubId(90)), None));
}

#[test]
fn everything_that_stands_in_the_way_is_named_and_nothing_goes() {
    let library = Library::new();
    let family = family(&library);
    let original = family.first.id;
    let translated = family.translated.id;
    library.write(&format!(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             SELECT 5, 'L-5', 'Fictícia', id, 1, '2026-01-01', '2027-01-01'
             FROM branches LIMIT 1;
         INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT id, 5, home_branch, '2026-12-01', '2026-12-15', 0
             FROM items WHERE barcode = 'FICT-O1';
         INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
             SELECT 5, {translated}, home_branch, 1, '2026-12-01', '2026-12-01T10:00:00'
             FROM items WHERE barcode = 'FICT-T1';
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             SELECT 77, {original}, id, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15'
             FROM branches LIMIT 1;
         INSERT INTO instance_hosts (part_id, entry, host_id) VALUES ({{other}}, 9, {original});
         INSERT INTO repo_deposits (id, instance_id, state, created_at)
             VALUES (zeroblob(16), {translated}, 'draft', 1);"
    ));
    let before = sizes(&library);
    let read = preview(&library, family.hub);
    assert_eq!(
        reasons(&read),
        [
            (original, "on-loan"),
            (original, "subscription"),
            (original, "host-or-part"),
            (translated, "last-item-for-hold"),
            (translated, "deposit"),
        ]
    );
    assert_eq!(read.obstacles[1].why, KeptFor::Subscription(77));
    assert!(matches!(
        &read.obstacles[2].why,
        KeptFor::HostOrPart(other) if other.block.id == library.full.other
            && other.title == "Registro vizinho"
    ));
    assert!(matches!(
        &read.obstacles[0].why,
        KeptFor::Item { label, reason: DeleteRefusal::OnLoan, by: None, .. } if label == "FICT-O1"
    ));
    // The hold keeps its record, so none is cancelled.
    assert_eq!(read.holds, 0);
    assert_eq!(
        refused(library.run(command(&read, None))),
        DeletionRefusal::Kept(read.obstacles)
    );
    assert_eq!(sizes(&library), before);

    // Without the Item no copy can fill the hold: it goes, and is counted.
    library.write(&format!(
        "DELETE FROM items WHERE instance_id = {translated}; DELETE FROM repo_deposits;"
    ));
    let read = preview(&library, family.translated);
    assert_eq!((read.holds, reasons(&read)), (1, vec![]));
    let gone = deleted(library.run(command(&read, Some(EmptiedAbove::Stay))));
    assert_eq!(gone.holds, 1);
    assert_eq!(
        library.number_of("SELECT count(*) FROM ended_holds WHERE outcome = 'CANCELLED'"),
        1
    );
}

#[test]
fn what_changed_since_the_preview_is_not_deleted() {
    let library = Library::new();
    let family = family(&library);
    let first = preview(&library, family.hub);
    // An edition changed: the block read is another one.
    library.write(&format!(
        "UPDATE instances SET row_version = row_version + 1 WHERE id = {};",
        family.first.id
    ));
    assert_eq!(
        refused(library.run(command(&first, None))),
        DeletionRefusal::Changed(family.hub)
    );
    // Items that the preview did not show.
    let mut unseen = preview(&library, family.first);
    unseen.items = 0;
    assert_eq!(
        refused(library.run(command(&unseen, Some(EmptiedAbove::Stay)))),
        DeletionRefusal::Changed(family.first)
    );

    // Two people delete the same block: the second hears that it is gone.
    let read = preview(&library, family.hub);
    let edition = preview(&library, family.second);
    deleted(library.run(command(&read, None)));
    for (read, block) in [(&read, family.hub), (&edition, family.second)] {
        assert_eq!(
            refused(library.run(command(read, None))),
            DeletionRefusal::Gone(block)
        );
        assert_eq!(library.store.deletion_preview(block).unwrap(), None);
    }

    // Two people delete the last two editions: the second was not asked about the Work.
    let library = Library::new();
    let family = self::family(&library);
    let mine = preview(&library, family.first);
    let theirs = preview(&library, family.second);
    deleted(library.run(command(&theirs, None)));
    assert_eq!(
        refused(library.run(command(&mine, None))),
        DeletionRefusal::Changed(family.first)
    );
}

#[test]
fn an_item_and_a_deletion_too_large_are_refused() {
    let library = Library::new();
    let family = family(&library);
    let item = at(EntityKind::Item, library.full.item);
    assert_eq!(library.store.deletion_preview(item).unwrap(), None);
    assert_eq!(
        refused(library.run(CatalogCommand::DeleteBlock(BlockDeletion {
            block: item,
            read: Vec::new(),
            with_items: false,
            emptied: None,
        }))),
        DeletionRefusal::NotABlock
    );
    library.write(&format!(
        "INSERT INTO items (instance_id, home_branch, holding_branch, policy_id)
             WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {MAX_DELETION})
             SELECT i.instance_id, i.home_branch, i.holding_branch, i.policy_id
             FROM n, items i WHERE i.barcode = 'FICT-O1';"
    ));
    let read = preview(&library, family.first);
    assert_eq!(read.size(), MAX_DELETION + 2);
    assert_eq!(
        refused(library.run(command(&read, Some(EmptiedAbove::Stay)))),
        DeletionRefusal::TooMany {
            count: MAX_DELETION + 2,
            max: MAX_DELETION
        }
    );
}

#[test]
fn deleting_a_block_needs_its_permissions() {
    let library = Library::new();
    let family = family(&library);
    let records = library.account("so-registros", &[Permission::DeleteRecords]);
    let items = library.account("so-exemplares", &[Permission::DeleteItems]);
    let refused = |answer: Answer| {
        matches!(
            answer,
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_)))
        )
    };
    let with_items = command(&preview(&library, family.first), Some(EmptiedAbove::Stay));
    assert!(refused(library.run_as(records, with_items.clone())));
    assert!(refused(library.run_as(items, with_items)));
    let without = command(&preview(&library, family.second), None);
    assert!(refused(library.run_as(items, without.clone())));
    deleted(library.run_as(records, without));
}

#[test]
fn the_history_says_what_was_deleted_with_what() {
    let library = Library::new();
    let family = family(&library);
    let changes = |entity: EntityRef| -> Vec<Change> {
        library
            .store
            .history(entity, 10)
            .unwrap()
            .into_iter()
            .map(|logged| entry(logged).change)
            .collect()
    };
    let gone = deleted(delete(&library, family.first, Some(EmptiedAbove::Stay)));
    // The Work above, which stayed.
    assert_eq!(gone.above, None.or(Some(family.original)));
    assert_eq!(
        changes(family.original).first(),
        Some(&Change::BlockDeleted(family.first))
    );
    let restored = library.restore(family.first);
    assert_eq!(restored.instances, [InstanceId(family.first.id)]);
    assert_eq!(restored.items.len(), 1);
    let history = changes(family.first);
    assert_eq!(
        history[..2],
        [Change::Restored, Change::BlockDeleted(family.first)]
    );
    let item = ItemId(restored.items[0].0);
    assert!(changes(at(EntityKind::Item, item.0)).contains(&Change::BlockDeleted(family.first)));
}
