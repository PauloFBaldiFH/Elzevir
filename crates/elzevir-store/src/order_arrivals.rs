// SPDX-License-Identifier: GPL-3.0-or-later
//! What arrived of what each staff member ordered, on SQLite
//! (docs/specs/interface/noticeboard.md, item 10).

use elzevir_app::board::{Arrival, Arrivals};
use elzevir_app::order_lines::LineId;
use elzevir_app::staff::StaffId;
use rusqlite::{Connection, params};

/// Tells whoever created `line` that it was received, unless `actor` is that person: who
/// received the book already knows.
pub(crate) fn tell(
    connection: &Connection,
    line: LineId,
    actor: Option<i64>,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT OR IGNORE INTO order_arrivals (staff_id, line_id)
         SELECT creator_id, id FROM order_lines
         WHERE id = ?1 AND creator_id IS NOT NULL AND creator_id IS NOT ?2",
        params![line.0, actor],
    )?;
    Ok(())
}

/// Takes the note of `line` away: its receipt was undone.
pub(crate) fn untell(connection: &Connection, line: LineId) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM order_arrivals WHERE line_id = ?1", [line.0])?;
    Ok(())
}

/// Takes from `staff`'s home the arrivals of `lines`; one already gone changes nothing.
pub(crate) fn seen(
    connection: &Connection,
    staff: StaffId,
    lines: &[LineId],
) -> rusqlite::Result<()> {
    let mut statement = connection
        .prepare_cached("DELETE FROM order_arrivals WHERE staff_id = ?1 AND line_id = ?2")?;
    for line in lines {
        statement.execute(params![staff.0, line.0])?;
    }
    Ok(())
}

/// The newest `limit` arrivals told to `staff`, and how many there are.
pub(crate) fn told(
    connection: &Connection,
    staff: StaffId,
    limit: usize,
) -> rusqlite::Result<Arrivals> {
    let total: i64 = connection.query_row(
        "SELECT count(*) FROM order_arrivals WHERE staff_id = ?1",
        [staff.0],
        |row| row.get(0),
    )?;
    let mut statement = connection.prepare_cached(
        "SELECT a.line_id, coalesce(i.title, d.title, ''), l.received, r.received_on
         FROM order_arrivals a
         JOIN order_lines l ON l.id = a.line_id
         JOIN order_line_receipts r ON r.line_id = a.line_id
         LEFT JOIN instances i ON i.id = l.instance_id
         LEFT JOIN deleted_instances d ON d.id = l.deleted_instance_id
         WHERE a.staff_id = ?1
         ORDER BY r.received_on DESC, a.line_id DESC LIMIT ?2",
    )?;
    let newest = statement
        .query_map(
            params![staff.0, i64::try_from(limit).unwrap_or(i64::MAX)],
            |row| {
                let day: String = row.get(3)?;
                Ok(Arrival {
                    line: LineId(row.get(0)?),
                    title: row.get(1)?,
                    copies: row.get(2)?,
                    on: day.parse().map_err(|error: jiff::Error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            3,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Arrivals {
        newest,
        total: usize::try_from(total).unwrap_or(0),
    })
}
