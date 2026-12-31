// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.move_work` and its undoing (docs/specs/catalog/moving.md, §5b).

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::record_bin::Unfit;
use elzevir_app::staff::Permission;
use elzevir_app::undo::Undone;
use elzevir_app::work_move::{EmptiedHub, WorkMove};
use elzevir_domain::catalog::{HubId, WorkId};
use elzevir_domain::statement::{EntityKind, Statement, Value};

use crate::library::{Answer, Library, at};
use crate::merge_refusals::refusal;
use crate::whole::{assert_same, snapshot, strings};

/// The library whose Hub nothing links to: the full record names it in statements of its own.
fn library() -> Library {
    let library = Library::new();
    library.write("DELETE FROM statements WHERE entity_kind = 1 AND entity_id = {hub};");
    library
}

impl Library {
    fn try_move_work(&self, work: i64, to: Option<i64>, emptied: EmptiedHub) -> Answer {
        self.run(CatalogCommand::MoveWork(WorkMove {
            work: WorkId(work),
            version: self.version("works", work),
            to: to.map(HubId),
            emptied,
        }))
    }

    /// Moves the Work, and says whether the Hub it left went with the move.
    fn move_work(&self, work: i64, to: Option<i64>, emptied: EmptiedHub) -> bool {
        match self.try_move_work(work, to, emptied) {
            Ok(CatalogOutput::WorkMoved { removed, .. }) => removed,
            other => panic!("expected the move, got {other:?}"),
        }
    }

    fn hub_of(&self, work: i64) -> i64 {
        self.number_of(&format!(
            "SELECT coalesce(hub_id, 0) FROM works WHERE id = {work}"
        ))
    }

    /// The places in saved lists, as "list family".
    fn places(&self) -> Vec<String> {
        strings(
            &self.connection(),
            "SELECT list_id || ' ' || head FROM saved_list_families ORDER BY list_id, head",
        )
    }

    fn newest_change(&self, kind: EntityKind, id: i64) -> Change {
        let logged = self.store.history(at(kind, id), 1).unwrap();
        entry(logged.first().unwrap().clone()).change
    }
}

#[test]
fn the_last_work_leaves_its_hub_and_undoing_brings_the_hub_back() {
    let library = library();
    let full = library.full;
    let before = snapshot(&library);
    let instance = library.version("instances", full.instance);

    assert!(library.move_work(full.work, None, EmptiedHub::Remove));

    assert_eq!(library.hub_of(full.work), 0);
    assert!(snapshot(&library)["hubs"].is_empty());
    assert!(library.version("instances", full.instance) > instance);
    assert_eq!(
        library.places(),
        [format!("1 w{}", full.work), format!("2 w{}", full.work)]
    );
    let undone = library.undo(library.last());
    assert_eq!(undone.hubs, [HubId(full.hub)]);
    assert_eq!(undone.unfit, []);
    assert_same(&snapshot(&library), &before);
}

#[test]
fn a_work_goes_to_another_hub_and_the_others_of_both_are_shown_again() {
    let library = library();
    let full = library.full;
    library.write(
        "INSERT INTO hubs (id, title) VALUES (71, 'Outro');
         INSERT INTO works (id, title, hub_id) VALUES (900, 'Fica', {hub}), (901, 'Já lá', 71);",
    );
    let before = snapshot(&library);
    let versions = |library: &Library| {
        [
            library.version("hubs", full.hub),
            library.version("hubs", 71),
            library.version("works", full.work),
            library.version("works", 900),
            library.version("works", 901),
            library.version("instances", full.instance),
        ]
    };
    let read = versions(&library);

    // The Hub has another Work, so it stays, whatever was asked (item 34).
    assert!(!library.move_work(full.work, Some(71), EmptiedHub::Remove));

    assert_eq!(library.hub_of(full.work), 71);
    assert_eq!(versions(&library), read.map(|version| version + 1));
    for (kind, id) in [
        (EntityKind::Work, full.work),
        (EntityKind::Hub, full.hub),
        (EntityKind::Hub, 71),
    ] {
        assert_eq!(library.newest_change(kind, id), Change::WorkMoved);
    }

    let mut hubs = library.undo(library.last()).hubs;
    hubs.sort_unstable();
    assert_eq!(hubs, [HubId(full.hub), HubId(71)]);
    assert_eq!(
        library.newest_change(EntityKind::Hub, 71),
        library.newest_change(EntityKind::Work, full.work)
    );
    assert_same(&snapshot(&library), &before);
    // Undoing is a save too: undone again, the Work goes back to where it was moved.
    library.undo(library.last());
    assert_eq!(library.hub_of(full.work), 71);
}

#[test]
fn a_work_of_its_own_leaves_its_places_in_lists_to_the_hub() {
    let library = library();
    let full = library.full;
    library.write(
        "DELETE FROM saved_list_families;
         INSERT INTO saved_list_families (list_id, head, added)
             VALUES (1, 'w{other_work}', 9), (2, 'h{hub}', 4);",
    );

    library.move_work(full.other_work, Some(full.hub), EmptiedHub::Keep);
    let hub = full.hub;
    assert_eq!(library.places(), [format!("1 h{hub}"), format!("2 h{hub}")]);

    library.undo(library.last());
    assert_eq!(library.hub_of(full.other_work), 0);
    assert_eq!(
        library.places(),
        [
            format!("1 h{hub}"),
            format!("1 w{}", full.other_work),
            format!("2 h{hub}")
        ]
    );
}

#[test]
fn undoing_follows_a_merged_hub_and_says_when_the_hub_is_gone() {
    let library = library();
    let full = library.full;
    library.move_work(full.work, None, EmptiedHub::Keep);
    let save = library.last();
    library.write("INSERT INTO hubs (id, title) VALUES (71, 'Outro');");
    let merge = library.merging_hubs(71, full.hub);
    let staff = library.account("fusao", &[Permission::MergeRecords]);
    library.merge_titles(staff, CatalogCommand::MergeHubs(merge));
    library.undo(save);
    assert_eq!(library.hub_of(full.work), 71);

    assert!(library.move_work(full.work, None, EmptiedHub::Remove));
    library.write("UPDATE deleted_hubs SET image = NULL, purged_at = '2026-12-31' WHERE id = 71;");
    let Undone { hubs, unfit, .. } = library.undo(library.last());
    assert_eq!(hubs, []);
    assert_eq!(unfit, [Unfit::HubMissing(HubId(71))]);
    assert_eq!(library.hub_of(full.work), 0);
}

#[test]
fn a_move_that_cannot_be_is_refused_and_writes_nothing() {
    let library = library();
    let full = library.full;
    let before = snapshot(&library);
    let keep = EmptiedHub::Keep;
    for (command, expected) in [
        ((full.work, 1, Some(99)), None),
        (
            (9999, 1, None),
            Some(CatalogRefusal::UnknownWork(WorkId(9999))),
        ),
    ] {
        let (work, version, to) = command;
        let found = refusal(library.run(CatalogCommand::MoveWork(WorkMove {
            work: WorkId(work),
            version: version + 100,
            to: to.map(HubId),
            emptied: keep,
        })));
        match expected {
            Some(expected) => assert_eq!(found, expected),
            None => assert!(matches!(found, CatalogRefusal::Stale { read: 101, .. })),
        }
    }
    assert_eq!(
        refusal(library.try_move_work(full.work, Some(99), keep)),
        CatalogRefusal::UnknownHub(HubId(99))
    );
    for (work, to) in [(full.work, Some(full.hub)), (full.other_work, None)] {
        assert_eq!(
            refusal(library.try_move_work(work, to, keep)),
            CatalogRefusal::WorkAlreadyThere
        );
    }
    assert_same(&snapshot(&library), &before);
}

#[test]
fn a_hub_that_another_block_links_to_can_only_stay() {
    let library = library();
    let full = library.full;
    let hub = at(EntityKind::Hub, full.hub);
    library.describe(
        at(EntityKind::Work, full.other_work),
        vec![Statement {
            property: "relatedTo".to_owned(),
            value: Value::Entity(hub),
        }],
    );
    let from = |library: &Library| {
        let moving = library.store.moving_work(WorkId(full.work)).unwrap();
        moving.unwrap().from.unwrap()
    };
    let left = from(&library);
    assert!(left.last);
    assert_eq!(left.title, "O hub inteiro");
    assert_eq!(left.kept_by.unwrap().title, "Registro vizinho");
    assert_eq!(
        refusal(library.try_move_work(full.work, None, EmptiedHub::Remove)),
        CatalogRefusal::HubStillNamed(HubId(full.hub))
    );
    assert_eq!(library.hub_of(full.work), full.hub);

    let version = library.version("hubs", full.hub);
    assert!(!library.move_work(full.work, None, EmptiedHub::Keep));
    assert_eq!(library.version("hubs", full.hub), version + 1);
    assert_eq!(library.store.moving_work(WorkId(9999)).unwrap(), None);
}
