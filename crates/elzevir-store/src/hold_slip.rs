// SPDX-License-Identifier: GPL-3.0-or-later
//! What the slip of a hold set aside says, read from SQLite
//! (docs/specs/circulation/holds.md, items 47 to 49).

use elzevir_app::holds::{HoldId, HoldSlip};
use elzevir_domain::hold::Found;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension};

use crate::branch_desks::PICKUP;
use crate::holds::date;

/// The slip of `hold`; `None` when no Item is set aside for it.
///
/// Koha: `C4::Reserves::ReserveSlip`
pub(crate) fn hold_slip(
    connection: &Connection,
    hold: HoldId,
) -> rusqlite::Result<Option<HoldSlip>> {
    let slip = connection
        .query_row(
            &format!(
                "SELECT h.patron_id, p.surname, coalesce(p.preferred_name, p.first_name), p.cardnumber, h.found, {PICKUP}, n.title,
                    (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                     WHERE c.work_id = n.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1),
                    i.barcode, i.call_number, h.waiting_since, h.expires_on, h.volume
             FROM holds h
             JOIN patrons p ON p.id = h.patron_id
             JOIN branches b ON b.id = h.pickup_id
             JOIN instances n ON n.id = h.instance_id
             LEFT JOIN items i ON i.id = h.item_id
             WHERE h.id = ?1 AND h.found IS NOT NULL"
            ),
            [hold.0],
            |row| {
                let found: String = row.get(4)?;
                let text = |column| {
                    row.get::<_, Option<String>>(column)
                        .map(|text| text.filter(|text| !text.is_empty()))
                };
                let day = |column| {
                    row.get::<_, Option<String>>(column)?
                        .map(|day| date(&day, column))
                        .transpose()
                };
                let Some(found) = Found::from_code(&found) else {
                    return Ok(None);
                };
                Ok(Some(HoldSlip {
                    patron: PatronId(row.get(0)?),
                    surname: row.get(1)?,
                    first_name: row.get(2)?,
                    cardnumber: row.get(3)?,
                    found,
                    pickup: row.get(5)?,
                    title: row.get(6)?,
                    author: text(7)?,
                    barcode: text(8)?,
                    call_number: text(9)?,
                    waiting_since: day(10)?,
                    last_day: day(11)?,
                    volume: text(12)?,
                }))
            },
        )
        .optional()?;
    Ok(slip.flatten())
}
