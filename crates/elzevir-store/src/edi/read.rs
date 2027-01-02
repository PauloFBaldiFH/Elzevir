// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the connections, the codes of the library and the messages.

use elzevir_app::edi::{
    ConnectionDetails, EdiConnection, EdiConnectionId, EdiKind, EdiMessage, EdiMessageId,
    EdiMessagePage, GivenBy, MESSAGE_PAGE_SIZE, OwnCode, Standing,
};
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::BranchId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

fn unknown(column: usize, text: &str) -> rusqlite::Error {
    let error = format!("unknown value `{text}`");
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
}

/// The day of a stored moment.
pub(super) fn day(row: &Row<'_>, column: usize) -> rusqlite::Result<Date> {
    let text: String = row.get(column)?;
    let moment = elzevir_domain::moment::stored(&text);
    Ok(moment.map_err(|_| unknown(column, &text))?.date())
}

fn given_by(row: &Row<'_>, column: usize) -> rusqlite::Result<GivenBy> {
    let text: String = row.get(column)?;
    GivenBy::of(&text).ok_or_else(|| unknown(column, &text))
}

/// The connections, by vendor and description.
pub(super) fn connections(db: &Connection) -> rusqlite::Result<Vec<EdiConnection>> {
    db.prepare_cached(
        "SELECT c.id, c.row_version, c.description, c.vendor_id, c.code, c.given_by, c.quotes,
                c.responses, c.invoices, c.is_on, v.name,
                (SELECT count(*) FROM edi_messages m WHERE m.connection_id = c.id)
         FROM edi_connections c JOIN vendors v ON v.id = c.vendor_id
         ORDER BY v.name COLLATE NAMES, c.description COLLATE NAMES, c.id",
    )?
    .query_map([], |row| {
        let mut kinds = Vec::new();
        for (kind, column) in EdiKind::ALL.into_iter().zip(6..) {
            if row.get(column)? {
                kinds.push(kind);
            }
        }
        Ok(EdiConnection {
            id: EdiConnectionId(row.get(0)?),
            row_version: row.get(1)?,
            details: ConnectionDetails {
                description: row.get(2)?,
                vendor: VendorId(row.get(3)?),
                code: row.get(4)?,
                given_by: given_by(row, 5)?,
                kinds,
                on: row.get(9)?,
            },
            vendor_name: row.get(10)?,
            messages: u64::try_from(row.get::<_, i64>(11)?).unwrap_or_default(),
        })
    })?
    .collect()
}

/// The codes of the library: that of the whole of it, and those of its branches by name.
pub(super) fn own_codes(db: &Connection) -> rusqlite::Result<Vec<OwnCode>> {
    db.prepare_cached(
        "SELECT o.branch_id, o.code, o.given_by FROM edi_own_codes o
         LEFT JOIN branches b ON b.id = o.branch_id
         ORDER BY o.branch_id IS NOT NULL, b.name COLLATE NAMES, b.id",
    )?
    .query_map([], |row| {
        Ok(OwnCode {
            branch: row.get::<_, Option<i64>>(0)?.map(BranchId),
            code: row.get(1)?,
            given_by: row.get(2)?,
        })
    })?
    .collect()
}

/// How many messages wait, for the module (item 23).
pub(crate) fn waiting(db: &Connection) -> rusqlite::Result<u64> {
    let waiting: i64 = db.query_row(
        "SELECT count(*) FROM edi_messages WHERE standing = 'waiting'",
        [],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(waiting).unwrap_or_default())
}

/// How many connections a vendor has (item 27).
pub(crate) fn connections_of_vendor(db: &Connection, vendor: VendorId) -> rusqlite::Result<u64> {
    let kept: i64 = db.query_row(
        "SELECT count(*) FROM edi_connections WHERE vendor_id = ?1",
        [vendor.0],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(kept).unwrap_or_default())
}

/// A message `m`, as [`of`] reads it.
const MESSAGE: &str = "SELECT m.id, m.row_version, m.connection_id, v.id, v.name, m.kind,
        m.number, m.order_number, m.lines, m.warnings, m.is_test, f.name, f.received_at,
        m.standing, m.reason
     FROM edi_messages m
     JOIN edi_connections c ON c.id = m.connection_id
     JOIN vendors v ON v.id = c.vendor_id
     JOIN edi_files f ON f.id = m.file_id";

fn standing(row: &Row<'_>, column: usize) -> rusqlite::Result<Standing> {
    let (stored, reason): (String, Option<String>) = (row.get(column)?, row.get(column + 1)?);
    match (stored.as_str(), reason) {
        ("waiting", None) => Ok(Standing::Waiting),
        ("done", None) => Ok(Standing::Done),
        ("set_aside", Some(reason)) => Ok(Standing::SetAside(reason)),
        _ => Err(unknown(column, &stored)),
    }
}

fn of(row: &Row<'_>) -> rusqlite::Result<EdiMessage> {
    let kind: String = row.get(5)?;
    let count = |column| -> rusqlite::Result<u64> {
        Ok(u64::try_from(row.get::<_, i64>(column)?).unwrap_or_default())
    };
    Ok(EdiMessage {
        id: EdiMessageId(row.get(0)?),
        row_version: row.get(1)?,
        connection: EdiConnectionId(row.get(2)?),
        vendor: VendorId(row.get(3)?),
        vendor_name: row.get(4)?,
        kind: EdiKind::of(&kind).ok_or_else(|| unknown(5, &kind))?,
        number: row.get(6)?,
        order_number: row.get(7)?,
        lines: count(8)?,
        warnings: count(9)?,
        test: row.get(10)?,
        file_name: row.get(11)?,
        received_on: day(row, 12)?,
        standing: standing(row, 13)?,
    })
}

/// A page of the messages that stand so (item 32).
pub(super) fn messages(
    db: &Connection,
    standing: &str,
    offset: usize,
) -> rusqlite::Result<EdiMessagePage> {
    let total: i64 = db
        .prepare_cached("SELECT count(*) FROM edi_messages WHERE standing = ?1")?
        .query_row([standing], |row| row.get(0))?;
    let limit = i64::try_from(MESSAGE_PAGE_SIZE).unwrap_or(i64::MAX);
    let offset = i64::try_from(offset).unwrap_or(i64::MAX);
    let rows = db
        .prepare_cached(
            &[
                MESSAGE,
                " WHERE m.standing = ?1 ORDER BY m.id DESC LIMIT ?2 OFFSET ?3",
            ]
            .concat(),
        )?
        .query_map(params![standing, limit, offset], of)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(EdiMessagePage {
        rows,
        total: usize::try_from(total).unwrap_or_default(),
    })
}

/// One message.
pub(super) fn message(db: &Connection, id: EdiMessageId) -> rusqlite::Result<Option<EdiMessage>> {
    db.prepare_cached(&[MESSAGE, " WHERE m.id = ?1"].concat())?
        .query_row([id.0], of)
        .optional()
}

/// The file of a message, and where the message is in it.
pub(super) struct File {
    pub(super) name: String,
    pub(super) bytes: Vec<u8>,
    pub(super) at: (usize, usize),
}

/// The file a message came in.
pub(super) fn file(db: &Connection, id: EdiMessageId) -> rusqlite::Result<Option<File>> {
    db.prepare_cached(
        "SELECT f.name, f.bytes, m.interchange_at, m.message_at
         FROM edi_messages m JOIN edi_files f ON f.id = m.file_id WHERE m.id = ?1",
    )?
    .query_row([id.0], |row| {
        let at = |column| -> rusqlite::Result<usize> {
            Ok(usize::try_from(row.get::<_, i64>(column)?).unwrap_or_default())
        };
        Ok(File {
            name: row.get(0)?,
            bytes: row.get(1)?,
            at: (at(2)?, at(3)?),
        })
    })
    .optional()
}
