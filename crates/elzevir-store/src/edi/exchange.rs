// SPDX-License-Identifier: GPL-3.0-or-later
//! Files that come and go by themselves, and messages applied with nobody at the page
//! (docs/specs/acquisitions/edifact.md, items 78 to 90).

use elzevir_app::baskets::BasketId;
use elzevir_app::edi::{
    Alone, EdiConnectionId, EdiKind, EdiMessageId, EdiOrderId, EdiRefusal, Exchange, Fault,
    FaultKind, Goes, Outgoing, ToApply, Way,
};
use elzevir_app::staff::StaffId;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{Failed, orders, read, refused, storage};
use crate::WriteTx;
use crate::cached::CachedStatements;

/// The most messages applied by themselves at once; the rest go in the next round.
const MAX_APPLIED: i64 = 500;

/// Migration 542: what a connection does with nobody at the page, and how an order goes.
/// Nothing at first, and no order made before goes by itself.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "edi_connections",
        &[
            (
                "folder",
                "ALTER TABLE edi_connections ADD COLUMN folder TEXT COLLATE NOCASE
                 CHECK (length(folder) BETWEEN 1 AND 50)",
            ),
            (
                "applies_quotes",
                "ALTER TABLE edi_connections ADD COLUMN applies_quotes INTEGER NOT NULL DEFAULT 0
                 CHECK (applies_quotes IN (0, 1))",
            ),
            (
                "applies_responses",
                "ALTER TABLE edi_connections ADD COLUMN applies_responses INTEGER NOT NULL
                 DEFAULT 0 CHECK (applies_responses IN (0, 1))",
            ),
            (
                "applies_invoices",
                "ALTER TABLE edi_connections ADD COLUMN applies_invoices INTEGER NOT NULL
                 DEFAULT 0 CHECK (applies_invoices IN (0, 1))",
            ),
            (
                "orders_quotes",
                "ALTER TABLE edi_connections ADD COLUMN orders_quotes INTEGER NOT NULL DEFAULT 0
                 CHECK (orders_quotes IN (0, 1))",
            ),
            (
                "in_name_of",
                "ALTER TABLE edi_connections ADD COLUMN in_name_of INTEGER
                 REFERENCES staff_accounts (id) ON DELETE SET NULL",
            ),
        ],
    )?;
    connection.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS edi_connections_by_folder ON edi_connections (folder)",
    )?;
    crate::circulation_columns::add_missing_to(
        connection,
        "edi_orders",
        &[
            (
                "by_itself",
                "ALTER TABLE edi_orders ADD COLUMN by_itself INTEGER NOT NULL DEFAULT 0
                 CHECK (by_itself IN (0, 1))",
            ),
            ("sent_at", "ALTER TABLE edi_orders ADD COLUMN sent_at TEXT"),
        ],
    )
}

/// No other connection has the folder (item 78).
pub(super) fn fits(
    db: &Connection,
    alone: &Alone,
    but: Option<EdiConnectionId>,
) -> Result<(), Failed> {
    let Some(folder) = &alone.folder else {
        return Ok(());
    };
    // Files go by a folder or by a server (item 91).
    let by_server = db
        .prepare_cached("SELECT 1 FROM edi_servers WHERE connection_id = ?1")
        .and_then(|mut query| query.exists([but.map(|one| one.0)]))
        .map_err(storage)?;
    if by_server {
        return Err(refused(EdiRefusal::FolderAndServer));
    }
    let taken: Option<String> = db
        .prepare_cached(
            "SELECT description FROM edi_connections WHERE folder = ?1 AND id IS NOT ?2",
        )
        .and_then(|mut query| {
            let others = params![folder, but.map(|one| one.0)];
            query.query_row(others, |row| row.get(0)).optional()
        })
        .map_err(storage)?;
    taken.map_or(Ok(()), |other| Err(refused(EdiRefusal::FolderTaken(other))))
}

/// Keeps what the connection does with nobody at the page, and in whose name (item 88).
pub(super) fn save(tx: &WriteTx<'_>, id: EdiConnectionId, alone: &Alone) -> Result<(), Failed> {
    let applies = |kind| alone.applies.contains(&kind);
    let db = tx.connection();
    db.execute_cached(
        "UPDATE edi_connections
         SET folder = ?2, applies_quotes = ?3, applies_responses = ?4, applies_invoices = ?5,
             orders_quotes = ?6, in_name_of = ?7
         WHERE id = ?1",
        params![
            id.0,
            alone.folder,
            applies(EdiKind::Quote),
            applies(EdiKind::Response),
            applies(EdiKind::Invoice),
            alone.orders,
            tx.actor().filter(|_| !alone.applies.is_empty()),
        ],
    )
    .map_err(storage)?;
    // What was told was of the connection as it was.
    db.execute_cached("DELETE FROM edi_faults WHERE connection_id = ?1", [id.0])
        .map_err(storage)?;
    Ok(())
}

/// What a connection does with nobody at the page, from its five columns from `first` on.
pub(super) fn alone_of(row: &Row<'_>, first: usize) -> rusqlite::Result<Alone> {
    let mut applies = Vec::new();
    for (kind, column) in EdiKind::ALL.into_iter().zip(first + 1..) {
        if row.get(column)? {
            applies.push(kind);
        }
    }
    Ok(Alone {
        folder: row.get(first)?,
        applies,
        orders: row.get(first + 4)?,
    })
}

/// What could not be done at the last round of a connection.
pub(super) fn faults(db: &Connection, id: EdiConnectionId) -> rusqlite::Result<Vec<Fault>> {
    db.prepare_cached(
        "SELECT file, kind FROM edi_faults WHERE connection_id = ?1 ORDER BY file, kind",
    )?
    .query_map([id.0], |row| {
        let kind: String = row.get(1)?;
        Ok(Fault {
            file: row.get(0)?,
            kind: FaultKind::of(&kind).ok_or_else(|| read::unknown(1, &kind))?,
        })
    })?
    .collect()
}

/// The connections that are on and go by a folder or by a server, with the last order of each basket that
/// waits to go (items 83 and 84).
pub(super) fn exchanges(db: &Connection) -> rusqlite::Result<Vec<Exchange>> {
    let on: Vec<(EdiConnectionId, Way)> = db
        .prepare_cached(
            "SELECT c.id, c.folder FROM edi_connections c
             LEFT JOIN edi_servers s ON s.connection_id = c.id
             WHERE c.is_on = 1 AND (c.folder IS NOT NULL OR s.connection_id IS NOT NULL)
             ORDER BY c.id",
        )?
        .query_map([], |row| {
            let folder: Option<String> = row.get(1)?;
            let way = folder.map_or(Way::Server, Way::Folder);
            Ok((EdiConnectionId(row.get(0)?), way))
        })?
        .collect::<rusqlite::Result<_>>()?;
    on.into_iter()
        .map(|(connection, way)| {
            Ok(Exchange {
                connection,
                way,
                orders: waiting(db, connection)?,
            })
        })
        .collect()
}

fn waiting(db: &Connection, connection: EdiConnectionId) -> rusqlite::Result<Vec<Outgoing>> {
    db.prepare_cached(
        "SELECT o.id, o.basket_id, o.bytes FROM edi_orders o
         WHERE o.connection_id = ?1 AND o.by_itself = 1 AND o.sent_at IS NULL
           AND o.basket_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM edi_orders n
                           WHERE n.basket_id = o.basket_id AND n.id > o.id)
         ORDER BY o.id",
    )?
    .query_map([connection.0], |row| {
        Ok(Outgoing {
            order: EdiOrderId(row.get(0)?),
            basket: BasketId(row.get(1)?),
            bytes: row.get(2)?,
        })
    })?
    .collect()
}

/// How an order goes, from its columns `by_itself` and `sent_at`, from `first` on. One that
/// was not the last of its basket when it could go never goes: `last` is whether it is.
pub(super) fn goes(row: &Row<'_>, first: usize, last: bool) -> rusqlite::Result<Goes> {
    if row.get::<_, Option<String>>(first + 1)?.is_some() {
        return orders::moment(row, first + 1).map(Goes::Went);
    }
    let waits = row.get(first)? && last;
    Ok(if waits { Goes::Waits } else { Goes::ByHand })
}

/// Keeps what a round did (items 83 and 85).
pub(super) fn exchanged(
    db: &Connection,
    id: EdiConnectionId,
    (sent, faults): (&[EdiOrderId], &[Fault]),
    at: &Zoned,
) -> Result<(), Failed> {
    let kept = db
        .prepare_cached("SELECT 1 FROM edi_connections WHERE id = ?1")
        .and_then(|mut query| query.exists([id.0]))
        .map_err(storage)?;
    if !kept {
        return Err(refused(EdiRefusal::UnknownConnection));
    }
    for order in sent {
        db.execute_cached(
            "UPDATE edi_orders SET sent_at = ?3
             WHERE id = ?1 AND connection_id = ?2 AND sent_at IS NULL",
            params![order.0, id.0, at.to_string()],
        )
        .map_err(storage)?;
    }
    db.execute_cached("DELETE FROM edi_faults WHERE connection_id = ?1", [id.0])
        .map_err(storage)?;
    for fault in faults {
        db.execute_cached(
            "INSERT OR IGNORE INTO edi_faults (connection_id, file, kind) VALUES (?1, ?2, ?3)",
            params![id.0, fault.file, fault.kind.stored()],
        )
        .map_err(storage)?;
    }
    Ok(())
}

/// The messages of the kinds their connections apply by themselves, when nothing in them
/// warns (item 87).
pub(super) fn to_apply(db: &Connection) -> rusqlite::Result<Vec<ToApply>> {
    db.prepare_cached(
        "SELECT m.id, m.row_version, m.kind, m.connection_id, c.in_name_of, c.orders_quotes
         FROM edi_messages m JOIN edi_connections c ON c.id = m.connection_id
         WHERE m.standing = 'waiting' AND m.applied = 0 AND m.is_test = 0 AND m.warnings = 0
           AND c.is_on = 1 AND c.in_name_of IS NOT NULL
           AND CASE m.kind WHEN 'quote' THEN c.applies_quotes
                           WHEN 'response' THEN c.applies_responses
                           ELSE c.applies_invoices END = 1
         ORDER BY m.id LIMIT ?1",
    )?
    .query_map([MAX_APPLIED], |row| {
        let kind: String = row.get(2)?;
        Ok(ToApply {
            message: EdiMessageId(row.get(0)?),
            row_version: row.get(1)?,
            kind: EdiKind::of(&kind).ok_or_else(|| read::unknown(2, &kind))?,
            connection: EdiConnectionId(row.get(3)?),
            in_name_of: StaffId(row.get(4)?),
            orders: row.get(5)?,
        })
    })?
    .collect()
}
