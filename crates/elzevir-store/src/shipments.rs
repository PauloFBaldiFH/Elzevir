// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.shipment` and the pages of the shipments
//! (docs/specs/circulation/transfers.md, items 18 to 24).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::shipments::{
    FINISHED_SHOWN, MAX_SHIPMENT_ITEMS, Shipment, ShipmentCommand, ShipmentDone, ShipmentId,
    ShipmentItemState, ShipmentLine, ShipmentRefusal, ShipmentSummary, Shipments, ToShip,
    TravellingItem,
};
use elzevir_app::transfers::TransferId;
use elzevir_domain::catalog::{BranchId, ItemId};
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, StoreError};

type Applied = Result<ShipmentDone, CommandFailed<WriteRefusal>>;

fn refused(refusal: ShipmentRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Shipment(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies `circ.shipment`.
pub(crate) fn apply(
    connection: &Connection,
    command: &ShipmentCommand,
    actor: Option<i64>,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let (done, items) = match command {
        ShipmentCommand::Form {
            from,
            to,
            transfers,
            at,
        } => {
            let shipment = form(connection, (*from, *to), transfers, (at, actor))?;
            (
                ShipmentDone::Formed(shipment),
                items(connection, shipment, false)?,
            )
        }
        ShipmentCommand::Undo(shipment) => {
            let items = items(connection, *shipment, false)?;
            (undo(connection, *shipment)?, items)
        }
        ShipmentCommand::Close { shipment, at } => (
            close(connection, *shipment, at)?,
            items(connection, *shipment, true)?,
        ),
    };
    Ok(WriteOutput::Circulation(CirculationOutput::Shipment {
        done,
        items,
    }))
}

/// The Items of `shipment`, or only those `missing` from the bag: what was done shows in
/// the History of each.
fn items(
    connection: &Connection,
    shipment: ShipmentId,
    missing: bool,
) -> Result<Vec<ItemId>, CommandFailed<WriteRefusal>> {
    connection
        .prepare_cached(
            "SELECT s.item_id FROM shipment_items s
             WHERE s.shipment_id = ?1
               AND (NOT ?2 OR EXISTS (SELECT 1 FROM transfers t
                                      WHERE t.id = s.transfer_id AND t.arrived_at IS NULL))",
        )
        .and_then(|mut statement| {
            statement
                .query_map(params![shipment.0, missing], |row| row.get(0).map(ItemId))?
                .collect()
        })
        .map_err(storage)
}

fn form(
    connection: &Connection,
    (from, to): (BranchId, BranchId),
    transfers: &[TransferId],
    (at, actor): (&Zoned, Option<i64>),
) -> Result<ShipmentId, CommandFailed<WriteRefusal>> {
    if transfers.is_empty() || transfers.len() > MAX_SHIPMENT_ITEMS {
        return Err(refused(ShipmentRefusal::Size));
    }
    if from == to {
        return Err(refused(ShipmentRefusal::Changed));
    }
    connection
        .execute(
            "INSERT INTO shipments (from_branch, to_branch, sent_at, sent_by)
             SELECT f.id, t.id, ?3, ?4 FROM branches f JOIN branches t
             WHERE f.id = ?1 AND t.id = ?2",
            params![from.0, to.0, at.to_string(), actor],
        )
        .map_err(storage)
        .and_then(|formed| match formed {
            0 => Err(refused(ShipmentRefusal::Changed)),
            _ => Ok(()),
        })?;
    let shipment = connection.last_insert_rowid();
    let mut add = connection
        .prepare_cached(
            "INSERT INTO shipment_items (shipment_id, item_id, transfer_id)
             SELECT ?1, t.item_id, t.id FROM transfers t
             WHERE t.id = ?2 AND t.from_branch = ?3 AND t.to_branch = ?4
               AND t.arrived_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM shipment_items s WHERE s.transfer_id = t.id)",
        )
        .map_err(storage)?;
    for transfer in transfers {
        let added = add
            .execute([shipment, transfer.0, from.0, to.0])
            .map_err(storage)?;
        if added == 0 {
            return Err(refused(ShipmentRefusal::Changed));
        }
    }
    Ok(ShipmentId(shipment))
}

/// Whether `shipment` is open.
fn is_open(connection: &Connection, shipment: ShipmentId) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM shipments WHERE id = ?1 AND closed_at IS NULL)",
        [shipment.0],
        |row| row.get(0),
    )
}

/// How many of its Items arrived, and how many are on their way.
fn counts(connection: &Connection, shipment: ShipmentId) -> rusqlite::Result<(u32, u32)> {
    connection.query_row(
        "SELECT count(t.arrived_at), count(t.id) - count(t.arrived_at)
         FROM shipment_items s LEFT JOIN transfers t ON t.id = s.transfer_id
         WHERE s.shipment_id = ?1",
        [shipment.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

fn undo(connection: &Connection, shipment: ShipmentId) -> Applied {
    if !is_open(connection, shipment).map_err(storage)? {
        return Err(refused(ShipmentRefusal::NotOpen));
    }
    if counts(connection, shipment).map_err(storage)?.0 > 0 {
        return Err(refused(ShipmentRefusal::Received));
    }
    connection
        .execute("DELETE FROM shipments WHERE id = ?1", [shipment.0])
        .map_err(storage)?;
    Ok(ShipmentDone::Undone)
}

fn close(connection: &Connection, shipment: ShipmentId, at: &Zoned) -> Applied {
    let closed = connection
        .execute(
            "UPDATE shipments SET closed_at = ?2 WHERE id = ?1 AND closed_at IS NULL",
            params![shipment.0, at.to_string()],
        )
        .map_err(storage)?;
    if closed == 0 {
        return Err(refused(ShipmentRefusal::NotOpen));
    }
    let (_, missing) = counts(connection, shipment).map_err(storage)?;
    Ok(ShipmentDone::Closed { missing })
}

/// Reads the four columns of an Item from `first` on.
fn travelling(row: &Row<'_>, first: usize) -> rusqlite::Result<TravellingItem> {
    Ok(TravellingItem {
        barcode: row.get(first)?,
        title: row.get(first + 1)?,
        call_number: row.get(first + 2)?,
        reason: row.get(first + 3)?,
    })
}

/// The open transfers from `branch` that left with no shipment.
fn to_ship(connection: &Connection, branch: BranchId) -> rusqlite::Result<Vec<ToShip>> {
    connection
        .prepare_cached(
            "SELECT t.id, t.to_branch, b.name, i.barcode, n.title, i.call_number, t.reason
             FROM transfers t
             JOIN items i ON i.id = t.item_id
             JOIN instances n ON n.id = i.instance_id
             JOIN branches b ON b.id = t.to_branch
             WHERE t.from_branch = ?1 AND t.arrived_at IS NULL AND t.to_branch <> t.from_branch
               AND NOT EXISTS (SELECT 1 FROM shipment_items s WHERE s.transfer_id = t.id)
             ORDER BY b.name COLLATE NAMES, b.id, t.sent_at, t.id",
        )?
        .query_map([branch.0], |row| {
            Ok(ToShip {
                transfer: TransferId(row.get(0)?),
                to: BranchId(row.get(1)?),
                to_name: row.get(2)?,
                item: travelling(row, 3)?,
            })
        })?
        .collect()
}

/// A shipment in a line; a query ends it with its conditions.
const SUMMARY: &str = "SELECT s.id, s.from_branch, f.name, s.to_branch, d.name, s.sent_at, a.login,
            s.closed_at IS NOT NULL,
            (SELECT count(*) FROM shipment_items x WHERE x.shipment_id = s.id),
            (SELECT count(*) FROM shipment_items x JOIN transfers t ON t.id = x.transfer_id
             WHERE x.shipment_id = s.id AND t.arrived_at IS NOT NULL),
            (SELECT count(*) FROM shipment_items x JOIN transfers t ON t.id = x.transfer_id
             WHERE x.shipment_id = s.id AND t.arrived_at IS NULL) AS on_the_way
     FROM shipments s
     JOIN branches f ON f.id = s.from_branch
     JOIN branches d ON d.id = s.to_branch
     LEFT JOIN staff_accounts a ON a.id = s.sent_by";

fn summary(row: &Row<'_>) -> rusqlite::Result<ShipmentSummary> {
    let sent_at: String = row.get(5)?;
    Ok(ShipmentSummary {
        id: ShipmentId(row.get(0)?),
        from: BranchId(row.get(1)?),
        from_name: row.get(2)?,
        to: BranchId(row.get(3)?),
        to_name: row.get(4)?,
        sent_at: elzevir_domain::moment::stored(&sent_at).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                5,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        sent_by: row.get(6)?,
        closed: row.get(7)?,
        items: row.get(8)?,
        arrived: row.get(9)?,
        on_the_way: row.get(10)?,
    })
}

/// The shipments of `branch` and what is to leave from it.
pub(crate) fn of_branch(connection: &Connection, branch: BranchId) -> rusqlite::Result<Shipments> {
    let mut page = Shipments {
        to_ship: to_ship(connection, branch)?,
        ..Shipments::default()
    };
    // Those that wait for something, the oldest first.
    let open: Vec<ShipmentSummary> = connection
        .prepare_cached(&format!(
            "{SUMMARY} WHERE ?1 IN (s.from_branch, s.to_branch) AND s.closed_at IS NULL
                 AND on_the_way > 0 ORDER BY s.id"
        ))?
        .query_map([branch.0], summary)?
        .collect::<rusqlite::Result<_>>()?;
    for shipment in open {
        if shipment.from == branch {
            page.leaving.push(shipment);
        } else {
            page.coming.push(shipment);
        }
    }
    page.finished = connection
        .prepare_cached(&format!(
            "{SUMMARY} WHERE ?1 IN (s.from_branch, s.to_branch)
                 AND (s.closed_at IS NOT NULL OR on_the_way = 0) ORDER BY s.id DESC LIMIT ?2"
        ))?
        .query_map(
            params![branch.0, i64::try_from(FINISHED_SHOWN).unwrap_or(i64::MAX)],
            summary,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(page)
}

/// A shipment with its list.
pub(crate) fn one(
    connection: &Connection,
    shipment: ShipmentId,
) -> rusqlite::Result<Option<Shipment>> {
    let Some(summary) = connection
        .prepare_cached(&format!("{SUMMARY} WHERE s.id = ?1"))?
        .query_row([shipment.0], summary)
        .optional()?
    else {
        return Ok(None);
    };
    let lines = connection
        .prepare_cached(
            // An Item deleted later is read from where its deletion kept it.
            "SELECT coalesce(i.barcode, d.barcode), coalesce(n.title, d.title, '') AS title,
                    coalesce(i.call_number, d.call_number), t.reason, t.id IS NULL,
                    t.arrived_at IS NOT NULL
             FROM shipment_items s
             LEFT JOIN items i ON i.id = s.item_id
             LEFT JOIN instances n ON n.id = i.instance_id
             LEFT JOIN deleted_items d ON d.id = s.item_id
             LEFT JOIN transfers t ON t.id = s.transfer_id
             WHERE s.shipment_id = ?1 ORDER BY title COLLATE NAMES, s.item_id",
        )?
        .query_map([shipment.0], |row| {
            let (left, arrived): (bool, bool) = (row.get(4)?, row.get(5)?);
            Ok(ShipmentLine {
                item: travelling(row, 0)?,
                state: if left {
                    ShipmentItemState::Left
                } else if arrived {
                    ShipmentItemState::Arrived
                } else {
                    ShipmentItemState::OnTheWay
                },
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    // Both moments are written in the library's time zone, so their days compare.
    let unlisted = connection
        .prepare_cached(
            "SELECT i.barcode, n.title, i.call_number, t.reason
             FROM shipments s
             JOIN transfers t ON t.from_branch = s.from_branch AND t.to_branch = s.to_branch
             JOIN items i ON i.id = t.item_id
             JOIN instances n ON n.id = i.instance_id
             WHERE s.id = ?1 AND substr(t.arrived_at, 1, 19) >= substr(s.sent_at, 1, 19)
               AND (s.closed_at IS NULL
                    OR substr(t.arrived_at, 1, 19) <= substr(s.closed_at, 1, 19))
               AND NOT EXISTS (SELECT 1 FROM shipment_items x WHERE x.transfer_id = t.id)
             ORDER BY t.arrived_at, t.id",
        )?
        .query_map([shipment.0], |row| travelling(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(Shipment {
        summary,
        lines,
        unlisted,
    }))
}
