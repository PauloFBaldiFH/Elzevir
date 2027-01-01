// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items Koha keeps in others (docs/specs/migration/koha-circulation.md, items 35 to 37).

use std::collections::BTreeMap;

use elzevir_app::koha_migration::{KohaCirculationMigrated, KohaKitItem};
use rusqlite::{Connection, params};

use crate::StoreError;
use crate::koha_circulation::{Found, item};

/// Puts each Item in its kit, once.
pub(crate) fn add_kits(
    connection: &Connection,
    kits: &[KohaKitItem],
    done: &mut KohaCirculationMigrated,
) -> Result<(), StoreError> {
    for row in kits {
        match add(connection, row)? {
            Ok(true) => done.kits += 1,
            Ok(false) => done.kits_existing += 1,
            Err(why) => done.kits_left.push((row.item.itemnumber, why)),
        }
    }
    Ok(())
}

/// Puts one Item in its kit, and takes off it the numbers Koha gave it for being there.
fn add(connection: &Connection, row: &KohaKitItem) -> Result<Found<bool>, StoreError> {
    let kept = match item(connection, &row.item)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let kit = match item(connection, &row.kit)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let added = connection
        .prepare_cached(
            "INSERT INTO kit_items (item_id, kit_id, since, missing_since)
             SELECT ?1, ?2, ?3, ?4 WHERE ?1 <> ?2
             ON CONFLICT (item_id) DO NOTHING",
        )?
        .execute(params![
            kept,
            kit,
            row.since.to_string(),
            row.missing_since.map(|day| day.to_string())
        ])?;
    if added == 0 {
        return Ok(Ok(false));
    }
    let (in_kit, missing) = row.given;
    connection
        .prepare_cached("UPDATE items SET not_for_loan = 0 WHERE id = ?1 AND not_for_loan = ?2")?
        .execute(params![kept, in_kit])?;
    if row.missing_since.is_some() {
        connection
            .prepare_cached(
                "UPDATE items SET lost = 0, lost_on = NULL WHERE id = ?1 AND lost = ?2",
            )?
            .execute(params![kept, missing])?;
    }
    Ok(Ok(true))
}

/// The Items in a kit that came from Koha, by `itemnumber`: that of the kit.
pub(crate) fn found(connection: &Connection) -> Result<BTreeMap<u64, u64>, StoreError> {
    let numbers = connection
        .prepare(
            "SELECT CAST(o.external_id AS INTEGER), CAST(h.external_id AS INTEGER)
             FROM kit_items k
             JOIN item_origins o ON o.item_id = k.item_id AND o.system = 'koha.itemnumber'
             JOIN item_origins h ON h.item_id = k.kit_id AND h.system = 'koha.itemnumber'",
        )?
        .query_map([], |row| {
            let (item, kit): (i64, i64) = (row.get(0)?, row.get(1)?);
            Ok((item.unsigned_abs(), kit.unsigned_abs()))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(numbers)
}
