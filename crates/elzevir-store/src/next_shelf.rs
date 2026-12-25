// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads the shelf around an Item for the public (docs/specs/opac/next-shelf.md).

use elzevir_app::next_shelf::{
    NextShelf, PublicShelves, ShelfAround, ShelfPart, ShelfReadError, StandingItem, around,
};
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, ItemId, SublocationId};
use elzevir_domain::shelf_order::ShelfScheme;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::{ElzevirStore, StoreError};

/// What the public finds on a shelf: a call number, and neither lost, withdrawn nor hidden.
const STANDING: &str = "
SELECT i.id, i.instance_id, i.call_number, i.home_branch, i.sublocation_id, i.collection_id
FROM items i JOIN instances n ON n.id = i.instance_id
WHERE i.withdrawn = 0 AND i.lost = 0 AND trim(coalesce(i.call_number, '')) <> ''
  AND n.opac_hidden = 0
  AND NOT EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = i.id)";

fn standing(row: &Row<'_>) -> rusqlite::Result<StandingItem> {
    Ok(StandingItem {
        item: ItemId(row.get(0)?),
        instance: InstanceId(row.get(1)?),
        number: row.get(2)?,
        branch: BranchId(row.get(3)?),
        location: row.get::<_, Option<i64>>(4)?.map(SublocationId),
        collection: row.get::<_, Option<i64>>(5)?.map(CollectionId),
    })
}

fn read(
    c: &Connection,
    item: ItemId,
    extent: NextShelf,
    library: ShelfScheme,
) -> rusqlite::Result<Option<ShelfAround>> {
    let snapshot = c.unchecked_transaction()?;
    let Some(here) = snapshot
        .prepare_cached(&format!("{STANDING} AND i.id = ?1"))?
        .query_row([item.0], standing)
        .optional()?
    else {
        return Ok(None);
    };
    // An Item with no location, or no collection, stands with the others that have none.
    let shelf = snapshot
        .prepare_cached(&format!(
            "{STANDING} AND (?1 IS NULL OR i.home_branch = ?1)
             AND (NOT ?2 OR i.sublocation_id IS ?3) AND (NOT ?4 OR i.collection_id IS ?5)"
        ))?
        .query_map(
            params![
                extent.has(ShelfPart::Branch).then_some(here.branch.0),
                extent.has(ShelfPart::Location),
                here.location.map(|id| id.0),
                extent.has(ShelfPart::Collection),
                here.collection.map(|id| id.0),
            ],
            standing,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(around(here, shelf, library)))
}

/// Adds the choice of the next shelf, on and within all three as in a new Koha (item 1).
pub(crate) fn add_choice(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('catalog_settings')
                        WHERE name = 'next_shelf')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE catalog_settings ADD COLUMN next_shelf TEXT NOT NULL
                 DEFAULT 'shown,branch,location,collection';",
        )?;
    }
    Ok(())
}

impl PublicShelves for ElzevirStore {
    fn around(
        &self,
        item: ItemId,
        extent: NextShelf,
        library: ShelfScheme,
    ) -> Result<Option<ShelfAround>, ShelfReadError> {
        self.readers()
            .read(|c| read(c, item, extent, library))
            .map_err(|error| ShelfReadError(Box::new(error)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::next_shelf::ShelfPart::{Branch, Collection, Location};

    #[test]
    fn the_shelf_goes_as_far_as_chosen_and_has_only_what_the_public_finds() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, instance_id, call_number, home_branch,
                 sublocation_id, collection_id, withdrawn, lost);
             CREATE TABLE instances (id INTEGER PRIMARY KEY, opac_hidden);
             CREATE TABLE opac_hidden_items (id);
             INSERT INTO instances VALUES (1,0),(2,0),(3,0),(4,0),(5,0),(6,1),(7,0),(8,0),(9,0);
             INSERT INTO items VALUES
                 (1, 1, '100 M', 1, 5, NULL, 0, 0),
                 (2, 2, '100 L', 1, 5, NULL, 0, 0),
                 (3, 3, '100 N', 1, 6, NULL, 0, 0),
                 (4, 4, '100 O', 2, 5, NULL, 0, 0),
                 (5, 5, '100 P', 1, 5, 9, 0, 0),
                 (6, 6, '100 Q', 1, 5, NULL, 0, 0),
                 (7, 7, '100 R', 1, 5, NULL, 1, 0),
                 (8, 8, '100 S', 1, 5, NULL, 0, 1),
                 (9, 9, '100 T', 1, 5, NULL, 0, 0),
                 (10, 9, '  ', 1, 5, NULL, 0, 0);
             INSERT INTO opac_hidden_items VALUES (9);",
        )
        .unwrap();
        let walk = |parts: &[ShelfPart]| {
            let extent = NextShelf::of(parts.iter().copied());
            let found = read(&db, ItemId(1), extent, ShelfScheme::Dewey)
                .unwrap()
                .unwrap();
            let side = |items: Vec<StandingItem>| -> Vec<i64> {
                items.into_iter().map(|one| one.item.0).collect()
            };
            (side(found.before), side(found.after))
        };
        assert_eq!(walk(&[Branch, Location, Collection]), (vec![2], vec![]));
        assert_eq!(walk(&[Branch, Location]), (vec![2], vec![5]));
        assert_eq!(walk(&[Branch]), (vec![2], vec![3, 5]));
        assert_eq!(walk(&[]), (vec![2], vec![3, 4, 5]));
        for unseen in [6, 7, 8, 9, 10, 11] {
            let extent = NextShelf::default();
            let found = read(&db, ItemId(unseen), extent, ShelfScheme::Dewey).unwrap();
            assert_eq!(found, None, "{unseen}");
        }
    }
}
