// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's groups of Items, which are the volumes of a title
//! (docs/specs/circulation/volume-holds.md, items 16 to 18).

use elzevir_app::koha_migration::{KohaCirculationMigrated, KohaItemVolume};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::hold_volume::same_volume;
use rusqlite::{Connection, params};

use crate::StoreError;
use crate::koha_circulation::item;

/// Item 16: each Item says the name of its group, when that is not what it says already. An
/// enumeration of its own stays.
pub(crate) fn add_volumes(
    connection: &Connection,
    rows: &[KohaItemVolume],
    done: &mut KohaCirculationMigrated,
) -> Result<(), StoreError> {
    for row in rows {
        let id = match item(connection, &row.item)? {
            Ok(id) => id,
            Err(why) => {
                done.volumes.left.push((row.item.itemnumber, why));
                continue;
            }
        };
        let said = crate::hold_volumes::of_item(connection, ItemId(id))?;
        if said.is_some_and(|said| same_volume(&said, &row.volume)) {
            done.volumes.same += 1;
            continue;
        }
        let written = connection
            .prepare_cached(
                "INSERT INTO item_issues (item_id, enumeration) VALUES (?1, ?2)
                 ON CONFLICT (item_id) DO UPDATE SET enumeration = excluded.enumeration
                 WHERE trim(coalesce(item_issues.enumeration, '')) = ''",
            )?
            .execute(params![id, row.volume])?;
        if written > 0 {
            done.volumes.said += 1;
        } else {
            done.volumes.kept.push(row.item.itemnumber);
        }
    }
    Ok(())
}

/// Item 17: the hold asks for the volume, when an Item of its title says it. Says whether it
/// does.
pub(crate) fn ask_for(connection: &Connection, hold: i64, volume: &str) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "UPDATE holds SET volume = ?2
             WHERE id = ?1 AND EXISTS (SELECT 1 FROM item_volumes v
                                       WHERE v.instance_id = holds.instance_id
                                         AND v.key = lower(replace(?2, ' ', '')))",
        )?
        .execute(params![hold, volume])
        .map(|asked| asked > 0)
}
