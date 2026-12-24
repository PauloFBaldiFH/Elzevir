// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screen reads before a merge (docs/specs/catalog/record-merge.md, section 8):
//! each count is compared with what the merge then does.

use std::collections::BTreeSet;

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::history::HistoryReader;
use elzevir_app::record_merge::{
    Hindrance, HubManifest, Manifest, MergePreview, Merged, Moves, Pair, Side, WorkManifest,
};
use elzevir_domain::catalog::BatchId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use serde::de::DeserializeOwned;

use crate::library::{Library, at};
use crate::merge_titles::another_hub;

impl Library {
    fn compared(&self, kept: EntityRef, absorbed: EntityRef) -> Option<MergePreview> {
        self.store.merge_preview(kept, absorbed).unwrap()
    }

    fn manifest<M: DeserializeOwned>(&self, batch: BatchId) -> M {
        let kept: String = self
            .connection()
            .query_row(
                "SELECT manifest FROM record_merges WHERE batch_id = ?1",
                [batch.0],
                |row| row.get(0),
            )
            .unwrap();
        serde_json::from_str(&kept).unwrap()
    }

    /// The merge, found by its entry in the log, says that what moved goes back, and the
    /// History of both blocks leads to it.
    fn says_what_goes_back(&self, merged: &Merged, preview: &MergePreview) {
        let kept = self.store.save(merged.entry).unwrap().unwrap();
        assert_eq!(kept.kept, []);
        let merge = kept.merge.unwrap();
        assert_eq!(merge.moves, preview.moves);
        let (stays, goes) = preview.pair.titles();
        assert_eq!(merge.absorbed, (merged.absorbed, goes.to_owned()));
        assert_eq!(merge.kept, (merged.kept, stays.to_owned()));
        let moved: Vec<EntityRef> = merge.moved.iter().map(|(block, _)| *block).collect();
        assert_eq!(moved, merged.moved);
        assert!(merge.moved.iter().all(|(_, name)| !name.is_empty()));
        for block in [merged.kept, merged.absorbed] {
            assert_eq!(self.store.merges_of(block).unwrap(), [merged.entry]);
        }
    }
}

/// How many other entities the merge renamed: one that both relates to it and names it in a
/// statement is one.
fn named(merged: &Merged) -> usize {
    let each: BTreeSet<String> = merged
        .named
        .iter()
        .map(|named| format!("{named:?}"))
        .collect();
    each.len()
}

#[test]
fn an_instance_s_preview_counts_what_the_merge_moves() {
    let library = crate::merge_whole::surrounded();
    let staff = library.merger();
    let full = library.full;
    let [kept, absorbed] = [full.other, full.instance].map(|id| at(EntityKind::Instance, id));
    let preview = library.compared(kept, absorbed).unwrap();
    assert_eq!(preview.hindrances, []);
    assert!(preview.conflicts() > 0);
    let left: Vec<EntityRef> = preview.emptied.iter().map(|above| above.block).collect();

    let merged = library.merge(staff, library.merging(full.other, full.instance));
    let manifest: Manifest = library.manifest(merged.batch);
    let moved = &manifest.moved;
    library.says_what_goes_back(&merged, &preview);
    assert_eq!(
        preview.moves,
        Moves {
            items: moved.items.len(),
            holds: merged.holds,
            subscriptions: moved.subscriptions.len(),
            order_lines: moved.order_lines.len(),
            suggestions: moved.suggestions.len(),
            lists: moved.list_entries.len(),
            covers: moved.covers.len() + usize::from(moved.cover_link),
            deposits: usize::from(moved.deposit.is_some()),
            named: named(&merged),
            ..Moves::default()
        }
    );
    // The library has something of each, so that no count is right by being zero.
    let Moves {
        items,
        holds,
        subscriptions,
        order_lines,
        suggestions,
        lists,
        covers,
        deposits,
        ..
    } = preview.moves;
    for some in [
        items,
        holds,
        subscriptions,
        order_lines,
        suggestions,
        lists,
        covers,
        deposits,
    ] {
        assert!(some > 0, "{:?}", preview.moves);
    }
    assert_eq!(left, merged.emptied);
    let Pair::Instances(pair) = &preview.pair else {
        panic!("expected two Instances")
    };
    let parts = elzevir_app::undo::instance_parts(pair.merged.as_ref().unwrap(), &manifest.after);
    assert_eq!(parts, [], "the record it shows is the one the merge writes");
}

#[test]
fn the_preview_says_the_order_of_the_queue_and_nothing_of_who_waits() {
    let library = crate::merge_holds::library();
    let staff = library.merger();
    let full = library.full;
    // One is out of the queue, waiting for pickup.
    library.write(
        "UPDATE holds SET found = 'W', priority = 0, item_id = {plain}, waiting_since = '2026-11-20'
             WHERE id = 503;",
    );
    let [kept, absorbed] = [full.other, full.instance].map(|id| at(EntityKind::Instance, id));
    let preview = library.compared(kept, absorbed).unwrap();
    assert_eq!(preview.moves.holds, 2);
    assert_eq!(preview.queue, [Side::Kept, Side::Absorbed, Side::Kept]);
    assert!(!format!("{preview:?}").contains("FICT-5"));

    library.merge(staff, library.merging(full.other, full.instance));
    let queued: Vec<i64> = crate::merge_holds::queue(&library, full.other)
        .into_iter()
        .filter(|(_, priority)| *priority > 0)
        .map(|(hold, _)| hold)
        .collect();
    assert_eq!(queued, [502, 504, 501]);

    // Without a hold that moves, the queue stays as the staff left it: there is no new order.
    let library = crate::merge_holds::library();
    library.write("DELETE FROM holds WHERE instance_id = {instance};");
    assert_eq!(library.compared(kept, absorbed).unwrap().queue, []);
}

#[test]
fn the_preview_of_two_works_counts_what_moves_and_names_each_hub_that_may_be_left() {
    let (library, _) = crate::merge_titles::library();
    let staff = library.merger();
    let full = library.full;
    // List 1 already has the Hub of the one that stays; list 2 has neither.
    library.write(
        "INSERT INTO saved_list_families (list_id, head, added) VALUES (2, 'w{other_work}', 10);",
    );
    let [kept, absorbed] = [full.work, full.other_work].map(|id| at(EntityKind::Work, id));
    let preview = library.compared(kept, absorbed).unwrap();
    assert_eq!(preview.hindrances, []);
    assert_eq!(preview.emptied, [], "only one of them is in a Hub");
    let merge = library.merging_works(full.work, full.other_work);
    let merged = library.merge_titles(staff, CatalogCommand::MergeWorks(merge));
    let manifest: WorkManifest = library.manifest(merged.batch);
    library.says_what_goes_back(&merged, &preview);
    assert_eq!(
        preview.moves,
        Moves {
            instances: manifest.instances.len(),
            lists: manifest.lists.entered.len(),
            named: named(&merged),
            ..Moves::default()
        }
    );
    assert!(preview.moves.named > 0 && preview.moves.lists > 0);
    let Pair::Works(pair) = &preview.pair else {
        panic!("expected two Works")
    };
    let parts = elzevir_app::undo::work_parts(pair.merged.as_ref().unwrap(), &manifest.after);
    assert_eq!(parts, []);
    library.unmerge(staff, merged.batch);
    assert_eq!(
        library.store.save(merged.entry).unwrap().unwrap().merge,
        None
    );
    assert!(library.store.merges_of(kept).unwrap().is_empty());

    another_hub(&library);
    let preview = library.compared(kept, absorbed).unwrap();
    assert!(preview.chooses_hub());
    let hubs: Vec<(i64, &str)> = preview
        .emptied
        .iter()
        .map(|hub| (hub.block.id, hub.title.as_str()))
        .collect();
    assert_eq!(hubs.last(), Some(&(71, "Outro conjunto")));
    assert!(
        preview
            .names
            .contains(&(at(EntityKind::Hub, 71), "Outro conjunto".to_owned()))
    );
}

#[test]
fn the_preview_of_two_hubs_counts_their_works() {
    let (library, _) = crate::merge_titles::library();
    let staff = library.merger();
    let full = library.full;
    another_hub(&library);
    let [kept, absorbed] = [full.hub, 71].map(|id| at(EntityKind::Hub, id));
    let preview = library.compared(kept, absorbed).unwrap();
    assert_eq!(preview.conflicts(), 1);
    let merge = library.merging_hubs(full.hub, 71);
    let merged = library.merge_titles(staff, CatalogCommand::MergeHubs(merge));
    let manifest: HubManifest = library.manifest(merged.batch);
    library.says_what_goes_back(&merged, &preview);
    assert_eq!(
        preview.moves,
        Moves {
            works: manifest.works.len(),
            lists: manifest.lists.entered.len(),
            named: named(&merged),
            ..Moves::default()
        }
    );
    assert!(preview.moves.works > 0);
}

#[test]
fn what_stands_in_the_way_is_known_before_any_answer() {
    // The full Work relates to its neighbour, and each record has a deposit.
    let library = Library::new();
    let full = library.full;
    let [work, other] = [full.work, full.other_work].map(|id| at(EntityKind::Work, id));
    for (kept, absorbed) in [(work, other), (other, work)] {
        let preview = library.compared(kept, absorbed).unwrap();
        assert_eq!(preview.hindrances, [Hindrance::Related]);
    }
    library.write(
        "INSERT INTO repo_deposits (id, instance_id, state, created_at)
             VALUES (x'000000000000000000000000000000AB', {instance}, 'draft', 1),
                    (x'000000000000000000000000000000AC', {other}, 'draft', 1);",
    );
    let [kept, absorbed] = [full.other, full.instance].map(|id| at(EntityKind::Instance, id));
    let preview = library.compared(kept, absorbed).unwrap();
    assert_eq!(preview.hindrances, [Hindrance::BothDeposited]);

    for nothing in [
        (kept, kept),
        (kept, at(EntityKind::Instance, 9_999)),
        (kept, work),
        (
            at(EntityKind::Item, full.item),
            at(EntityKind::Item, full.plain),
        ),
    ] {
        assert_eq!(library.compared(nothing.0, nothing.1), None);
    }
}
