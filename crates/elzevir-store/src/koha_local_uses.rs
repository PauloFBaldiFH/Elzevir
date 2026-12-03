// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's in-house uses, in the write of the history
//! (docs/specs/migration/koha-circulation.md, items 22 and 23).

use elzevir_app::koha_migration::{KohaHistoryMigrated, KohaLocalUse};
use rusqlite::{Connection, params};

use crate::StoreError;
use crate::koha_circulation::{branch, item};

/// Item 22: each group of uses tops up the uses already kept for its Item, branch and
/// moment, so that a second run adds nothing; Koha's rows have no key of their own.
pub(crate) fn add_local_uses(
    connection: &Connection,
    uses: &[KohaLocalUse],
    done: &mut KohaHistoryMigrated,
) -> Result<(), StoreError> {
    for group in uses {
        let wanted = u64::from(group.count);
        let (Ok(item), Ok(branch)) = (
            item(connection, &group.item)?,
            branch(connection, &group.branch)?,
        ) else {
            done.local_uses_left += wanted;
            continue;
        };
        let kept: i64 = connection.query_row(
            "SELECT count(*) FROM local_uses WHERE item_id = ?1 AND branch_id = ?2 AND used_at = ?3",
            params![item, branch, group.used_at],
            |row| row.get(0),
        )?;
        let kept = u64::try_from(kept).unwrap_or(0).min(wanted);
        for _ in kept..wanted {
            connection.execute(
                "INSERT INTO local_uses (item_id, branch_id, used_at) VALUES (?1, ?2, ?3)",
                params![item, branch, group.used_at],
            )?;
        }
        done.local_uses_existing += kept;
        done.local_uses += wanted - kept;
    }
    Ok(())
}
