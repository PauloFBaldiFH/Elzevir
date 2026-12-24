// SPDX-License-Identifier: GPL-3.0-or-later
//! What refuses a merge and its undoing, and that nothing changes then
//! (docs/specs/catalog/record-merge.md, items 3, 4, 8 to 11 and 17).

use elzevir_app::catalog::{CatalogCommand, CatalogRefusal, InstanceChange, InstanceUpdate};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_move::ItemMove;
use elzevir_app::record_merge::{InstanceMerge, MergeRefusal, Standing, UnmergeRefusal};
use elzevir_app::staff::Permission;
use elzevir_app::undo::InstancePart;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::statement::{EntityKind, Statement, Value};
use elzevir_store::CommandFailed;

use crate::library::{Answer, Library, at, part_record, plain_record};
use crate::whole::{assert_same, snapshot};

pub(crate) fn refusal(answer: Answer) -> CatalogRefusal {
    match answer {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// The refusal of `merge`, which left everything as it was.
fn refused(
    library: &Library,
    staff: elzevir_app::staff::StaffId,
    merge: InstanceMerge,
) -> CatalogRefusal {
    let before = snapshot(library);
    let refusal = refusal(library.run_as(staff, CatalogCommand::MergeInstances(merge)));
    assert_same(&snapshot(library), &before);
    assert_eq!(
        library.number_of("SELECT count(*) FROM operation_batches"),
        0
    );
    refusal
}

#[test]
fn a_merge_that_cannot_be_is_refused_whole() {
    let library = Library::new();
    let staff = library.merger();
    let full = library.full;
    let merging = || library.merging(full.other, full.instance);

    let mut same = merging();
    same.absorbed = same.kept;
    assert_eq!(
        refused(&library, staff, same),
        CatalogRefusal::Merge(MergeRefusal::Same)
    );

    let mut gone = merging();
    gone.absorbed.id = InstanceId(9_999);
    assert_eq!(
        refused(&library, staff, gone),
        CatalogRefusal::UnknownInstance(InstanceId(9_999))
    );

    for stale in [true, false] {
        let mut merge = merging();
        let read = if stale {
            &mut merge.kept
        } else {
            &mut merge.absorbed
        };
        read.version -= 1;
        let (was, current) = (read.version, read.version + 1);
        assert_eq!(
            refused(&library, staff, merge),
            CatalogRefusal::Stale { read: was, current }
        );
    }

    let mut undecided = merging();
    undecided.decisions.clear();
    assert_eq!(
        refused(&library, staff, undecided),
        CatalogRefusal::Merge(MergeRefusal::Undecided(vec![
            InstancePart::Title,
            InstancePart::OpacHidden
        ]))
    );

    let mut emptied = merging();
    emptied.emptied = None;
    assert_eq!(
        refused(&library, staff, emptied),
        CatalogRefusal::Merge(MergeRefusal::Emptied(at(EntityKind::Work, full.work)))
    );

    // The neighbour's Work names the one that would go.
    library.write(
        "INSERT INTO work_relations (work_id, position, kind, related_work_id)
         VALUES ({other_work}, 0, 1, {work});",
    );
    let CatalogRefusal::Merge(MergeRefusal::EmptiedKept(by)) = refused(&library, staff, merging())
    else {
        panic!("expected the Work to be kept")
    };
    assert_eq!(by.block, at(EntityKind::Work, full.other_work));

    library.write(
        "INSERT INTO repo_deposits (id, instance_id, state, created_at)
         VALUES (x'00000000000000000000000000000001', {other}, 'draft', 1),
                (x'00000000000000000000000000000002', {instance}, 'draft', 1);",
    );
    assert_eq!(
        refused(&library, staff, merging()),
        CatalogRefusal::Merge(MergeRefusal::BothDeposited)
    );

    let nobody = library.account(
        "so-cataloga",
        &[Permission::Cataloguing, Permission::DeleteRecords],
    );
    let answer = library.run_as(nobody, CatalogCommand::MergeInstances(merging()));
    assert!(matches!(
        answer,
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::MergeRecords
        )))
    ));
}

#[test]
fn records_that_refer_to_each_other_are_not_merged() {
    let library = Library::new();
    let staff = library.merger();
    let journal = library.imported(&plain_record("9662001", "Revista", "FICT-R1"), "Revista");
    let issue = library.imported(
        &part_record("9662002", "Fascículo", "(XX-Ficticia)9662001"),
        "Fascículo",
    );
    let article = library.imported(
        &part_record("9662003", "Artigo", "(XX-Ficticia)9662002"),
        "Artigo",
    );
    for (kept, absorbed) in [(journal, issue), (article, journal), (journal, article)] {
        assert_eq!(
            refused(&library, staff, library.merging(kept, absorbed)),
            CatalogRefusal::Merge(MergeRefusal::Related),
            "{kept} {absorbed}"
        );
    }
    // One names the other in a statement, either way.
    let full = library.full;
    library.describe(
        at(EntityKind::Instance, full.other),
        vec![Statement {
            property: "relatedTo".to_owned(),
            value: Value::Entity(at(EntityKind::Instance, journal)),
        }],
    );
    for (kept, absorbed) in [(journal, full.other), (full.other, journal)] {
        assert_eq!(
            refused(&library, staff, library.merging(kept, absorbed)),
            CatalogRefusal::Merge(MergeRefusal::Related)
        );
    }
}

#[test]
fn everything_that_stands_in_the_way_of_undoing_is_named_at_once() {
    let library = Library::new();
    let staff = library.merger();
    let full = library.full;
    let third = library.imported(&plain_record("9663001", "Terceiro", "FICT-T1"), "Terceiro");
    // The third names the one that goes.
    let third_block = at(EntityKind::Instance, third);
    library.describe(
        third_block,
        vec![Statement {
            property: "relatedTo".to_owned(),
            value: Value::Entity(at(EntityKind::Instance, full.instance)),
        }],
    );
    library.write("DELETE FROM order_line_items; DELETE FROM serial_items;");
    library.write("UPDATE subscriptions SET instance_id = {instance};");
    let merged = library.merge(staff, library.merging(full.other, full.instance));
    assert_eq!(merged.named, [third_block]);

    // One change of each kind since.
    library
        .run(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: InstanceId(full.other),
            row_version: library.read(full.other).version,
            changes: vec![InstanceChange::Edition(Some("9. ed.".to_owned()))],
        })))
        .unwrap();
    library
        .run(CatalogCommand::MoveItem(ItemMove {
            item: ItemId(full.item),
            version: library.number_of(&format!(
                "SELECT row_version FROM items WHERE id = {}",
                full.item
            )),
            to: InstanceId(third),
        }))
        .unwrap();
    library.delete(&[full.plain]);
    library.write(&format!(
        "UPDATE subscriptions SET instance_id = {third};
         UPDATE order_lines SET instance_id = {third};
         UPDATE suggestions SET instance_id = {third};
         UPDATE gift_titles SET instance_id = {third};"
    ));
    library.describe(third_block, Vec::new());

    let before = snapshot(&library);
    assert_eq!(
        refusal(library.try_unmerge(staff, merged.batch)),
        CatalogRefusal::Unmerge(UnmergeRefusal::Kept(vec![
            Standing::Changed(vec![InstancePart::Edition]),
            Standing::Elsewhere(at(EntityKind::Item, full.item)),
            Standing::InBin(at(EntityKind::Item, full.plain)),
            Standing::Subscription(1),
            Standing::OrderLine(9),
            Standing::Suggestion(5),
            Standing::GiftTitle(13),
            Standing::Named(third_block),
        ]))
    );
    assert_same(&snapshot(&library), &before);
}
