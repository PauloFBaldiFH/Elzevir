// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's open transfers, in the write of loans and holds
//! (docs/specs/circulation/transfers.md, item 17).

use elzevir_app::koha_migration::{KohaCirculationMigrated, KohaTransfer, TransferLeftover};
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::koha_circulation::{branch, item};

/// Each transfer becomes its Item's open transfer. One the Item already has with the same
/// branches, reason and moment counts as migrated before; another, such as the one a hold
/// in transit opened, gives way to Koha's.
pub(crate) fn add_transfers(
    connection: &Connection,
    transfers: &[KohaTransfer],
    done: &mut KohaCirculationMigrated,
) -> Result<(), StoreError> {
    for transfer in transfers {
        let found = (
            item(connection, &transfer.item)?,
            branch(connection, &transfer.from)?,
            branch(connection, &transfer.to)?,
        );
        let (item, from, to) = match found {
            (Ok(item), Ok(from), Ok(to)) => (item, from, to),
            (Err(_), ..) => {
                done.transfers_left
                    .push((transfer.id, TransferLeftover::Item));
                continue;
            }
            _ => {
                done.transfers_left
                    .push((transfer.id, TransferLeftover::Branch));
                continue;
            }
        };
        let open: Option<(i64, i64, String, String)> = connection
            .query_row(
                "SELECT from_branch, to_branch, reason, sent_at FROM transfers
                 WHERE item_id = ?1 AND arrived_at IS NULL",
                [item],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let wanted = (from, to, transfer.reason.clone(), transfer.sent_at.clone());
        if open.as_ref() == Some(&wanted) {
            done.transfers_existing += 1;
            continue;
        }
        connection.execute(
            "DELETE FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL",
            [item],
        )?;
        connection.execute(
            "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![item, from, to, transfer.reason, transfer.sent_at],
        )?;
        done.transfers += 1;
    }
    Ok(())
}
