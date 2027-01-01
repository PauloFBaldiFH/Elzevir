// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a save of the Item grid (docs/specs/catalog/undo.md, items 8 to 12).

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::items::{ItemFields, ItemRow, ItemsUpdate, ReplacementPrice};
use elzevir_app::record_bin::MissingPlace;
use elzevir_app::undo::{Left, LeftWhy, UndoRefusal, parts};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money, PolicyId};
use elzevir_domain::statement::EntityKind;

use crate::library::{Library, at, plain_record};
use crate::undo::refusal;

impl Library {
    /// The columns of an Item as the grid reads them.
    fn fields(&self, item: i64) -> ItemFields {
        self.connection()
            .query_row(
                "SELECT barcode, inventory_number, home_branch, holding_branch, policy_id,
                        call_number, sublocation_id, collection_id, copy_number, price_cents
                 FROM items WHERE id = ?1",
                [item],
                |row| {
                    Ok(ItemFields {
                        barcode: row.get(0)?,
                        inventory_number: row.get(1)?,
                        home_branch: BranchId(row.get(2)?),
                        holding_branch: BranchId(row.get(3)?),
                        policy: PolicyId(row.get(4)?),
                        call_number: row.get(5)?,
                        location: row
                            .get::<_, Option<i64>>(6)?
                            .map(elzevir_domain::catalog::SublocationId),
                        collection: row
                            .get::<_, Option<i64>>(7)?
                            .map(elzevir_domain::catalog::CollectionId),
                        copy_number: row.get(8)?,
                        price: row.get::<_, Option<i64>>(9)?.map(Money),
                    })
                },
            )
            .unwrap()
    }

    /// Saves the grid of the full record and returns the audit entry.
    fn save_grid(&self, rows: Vec<(Option<i64>, ItemFields)>) -> i64 {
        let instance = self.full.instance;
        self.run(CatalogCommand::SaveItems(Box::new(ItemsUpdate {
            instance: InstanceId(instance),
            row_version: self.number_of(&format!(
                "SELECT row_version FROM instances WHERE id = {instance}"
            )),
            rows: rows
                .into_iter()
                .map(|(id, fields)| ItemRow {
                    id: id.map(ItemId),
                    fields,
                    replacement_price: ReplacementPrice::Kept,
                })
                .collect(),
            automatic: None,
        })))
        .unwrap();
        self.last()
    }

    /// Another branch and another policy, for an Item no course keeps in its branch
    /// (course-reserves.md, item 24).
    fn elsewhere(&self) -> (BranchId, PolicyId) {
        self.write(
            "DELETE FROM course_item_rules;
             INSERT INTO branches (id, name) VALUES (800, 'Filial Fictícia');
             INSERT INTO circulation_policies (id, name) VALUES (800, 'Outra política');",
        );
        (BranchId(800), PolicyId(800))
    }
}

#[test]
fn a_grid_goes_back_whole_and_what_the_desk_did_stays() {
    let library = Library::new();
    let full = library.full;
    let (branch, policy) = library.elsewhere();
    let (one, two) = (library.fields(full.item), library.fields(full.plain));
    // The two swap their barcodes, and a third is created.
    let changed = ItemFields {
        barcode: two.barcode.clone(),
        inventory_number: Some("T-9".to_owned()),
        home_branch: branch,
        holding_branch: branch,
        policy,
        call_number: Some("999 X".to_owned()),
        location: None,
        collection: None,
        copy_number: Some("ex. 9".to_owned()),
        price: Some(Money(99)),
    };
    let save = library.save_grid(vec![
        (Some(full.item), changed.clone()),
        (
            Some(full.plain),
            ItemFields {
                barcode: one.barcode.clone(),
                ..two.clone()
            },
        ),
        (
            None,
            ItemFields {
                barcode: Some("FICT-N1".to_owned()),
                ..two.clone()
            },
        ),
    ]);
    let created = library.number_of("SELECT id FROM items WHERE barcode = 'FICT-N1'");
    // Meanwhile the desk marks one damaged and moves it, and sees the other.
    library.write(
        "UPDATE items SET damaged = 1, damaged_on = '2026-12-21', holding_branch = home_branch
             WHERE id = {plain};
         UPDATE items SET holding_branch = (SELECT home_branch FROM items WHERE id = {plain})
             WHERE id = {item};
         UPDATE items SET last_seen = '2026-12-21' WHERE id = {item};",
    );
    let held = library.fields(full.item).holding_branch;
    let record = library
        .number_of(&library.numbered("SELECT row_version FROM instances WHERE id = {instance}"));

    let undone = library.undo(save);
    assert_eq!(
        undone.blocks,
        [
            at(EntityKind::Item, full.item),
            at(EntityKind::Item, full.plain)
        ]
    );
    assert_eq!(undone.records, [InstanceId(full.instance)]);
    assert_eq!(undone.created, [ItemId(created)]);
    assert_eq!(undone.left, []);
    assert_eq!(
        library.fields(full.item),
        ItemFields {
            holding_branch: held,
            ..one
        }
    );
    assert_eq!(library.fields(full.plain), two);
    assert_eq!(
        library.number_of(&library.numbered(
            "SELECT count(*) FROM items
             WHERE (id = {plain} AND damaged = 1) OR (id = {item} AND last_seen = '2026-12-21')"
        )),
        2
    );
    // The record rises once, not once for each Item.
    assert_eq!(
        library.number_of(
            &library.numbered("SELECT row_version FROM instances WHERE id = {instance}")
        ),
        record + 1
    );
}

#[test]
fn an_item_that_cannot_go_back_is_listed_and_the_others_do() {
    let library = Library::new();
    let full = library.full;
    let (branch, policy) = library.elsewhere();
    let (one, two) = (library.fields(full.item), library.fields(full.plain));
    let with = |fields: &ItemFields, barcode: &str, call_number: &str| ItemFields {
        barcode: Some(barcode.to_owned()),
        call_number: Some(call_number.to_owned()),
        ..fields.clone()
    };
    let save = library.save_grid(vec![
        (Some(full.item), with(&one, "FICT-A", "1")),
        (Some(full.plain), with(&two, "FICT-B", "2")),
    ]);
    // Another record takes the first one's barcode.
    library.import(&plain_record("9660003", "Registro novo", "FICT-W1"));
    let undone = library.undo(save);
    assert_eq!(undone.blocks, [at(EntityKind::Item, full.plain)]);
    assert_eq!(
        undone.left,
        [Left {
            block: at(EntityKind::Item, full.item),
            why: LeftWhy::BarcodeTaken("FICT-W1".to_owned()),
        }]
    );
    assert_eq!(library.fields(full.item), with(&one, "FICT-A", "1"));
    assert_eq!(library.fields(full.plain), two);

    // A branch and a policy that are gone.
    let moved = ItemFields {
        home_branch: branch,
        holding_branch: branch,
        policy,
        location: None,
        collection: None,
        ..library.fields(full.item)
    };
    library.save_grid(vec![(Some(full.item), moved.clone())]);
    let back = ItemFields {
        policy: two.policy,
        ..moved
    };
    let save = library.save_grid(vec![(Some(full.item), back.clone())]);
    library.write("DELETE FROM circulation_policies WHERE id = 800;");
    assert_eq!(
        refusal(library.try_undo(save)),
        UndoRefusal::AllLeft(vec![Left {
            block: at(EntityKind::Item, full.item),
            why: LeftWhy::PlaceMissing(MissingPlace::Policy("Outra política".to_owned())),
        }])
    );
    assert_eq!(library.fields(full.item), back);
}

#[test]
fn an_item_saved_again_stays_and_the_row_the_grid_did_not_change_is_not_a_save() {
    let library = Library::new();
    let full = library.full;
    let (one, two) = (library.fields(full.item), library.fields(full.plain));
    let called = |fields: &ItemFields, call_number: &str| ItemFields {
        call_number: Some(call_number.to_owned()),
        ..fields.clone()
    };
    let first = library.save_grid(vec![
        (Some(full.item), called(&one, "1")),
        (Some(full.plain), called(&two, "1")),
    ]);
    // The grid sends both rows, and only one changes.
    let second = library.save_grid(vec![
        (Some(full.item), called(&one, "2")),
        (Some(full.plain), called(&two, "1")),
    ]);
    let (before, after) = library.last_save(at(EntityKind::Item, full.item));
    assert!(!parts(&before, &after).unwrap().is_empty());

    let undone = library.undo(first);
    assert_eq!(undone.blocks, [at(EntityKind::Item, full.plain)]);
    assert_eq!(
        undone.left,
        [Left {
            block: at(EntityKind::Item, full.item),
            why: LeftWhy::Changed(Some(second)),
        }]
    );
    assert_eq!(
        library.undo(second).blocks,
        [at(EntityKind::Item, full.item)]
    );
    assert_eq!(library.fields(full.item), called(&one, "1"));
    assert_eq!(library.fields(full.plain), two);
}

/// lost-items.md, item 4: the replacement price is a column of the grid and is undone alone.
#[test]
fn the_replacement_price_is_saved_and_goes_back() {
    let library = Library::new();
    let item = library.full.item;
    let instance = library.full.instance;
    let price = || {
        library.number_of(&format!(
            "SELECT coalesce(replacement_price_cents, -1) FROM items WHERE id = {item}"
        ))
    };
    let before = price();
    library
        .run(CatalogCommand::SaveItems(Box::new(ItemsUpdate {
            instance: InstanceId(instance),
            row_version: library.number_of(&format!(
                "SELECT row_version FROM instances WHERE id = {instance}"
            )),
            rows: vec![ItemRow {
                id: Some(ItemId(item)),
                fields: library.fields(item),
                replacement_price: ReplacementPrice::Is(Some(Money(7700))),
            }],
            automatic: None,
        })))
        .unwrap();
    assert_eq!(price(), 7700);
    let save = library.last();
    assert_eq!(library.undo(save).left, []);
    assert_eq!(price(), before);
}
