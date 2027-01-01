// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages to the patron of a booking (docs/specs/circulation/bookings.md, section 6).

use elzevir_domain::booking::{BookedPeriod, BookingId};
use elzevir_domain::booking_notices::BookingNotice;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::period;
use crate::notice_destinations::{NewNotice, destinations, insert_notice};

/// What a message needs of an open booking.
struct Told {
    patron: PatronId,
    pickup: i64,
    title: String,
    period: BookedPeriod,
}

/// Queues the message about an open booking, by e-mail, from the branch it is picked up at. For
/// a patron without an address it is queued as failed, so that the library sees it.
///
/// Koha: `Koha::Booking::_send_notice`
pub(super) fn tell(
    connection: &Connection,
    booking: BookingId,
    (notice, reason): (BookingNotice, Option<&str>),
    at: &Zoned,
) -> rusqlite::Result<()> {
    let found = connection
        .prepare_cached(
            "SELECT b.patron_id, b.pickup_id, n.title, b.starts, b.ends
             FROM bookings b JOIN instances n ON n.id = b.instance_id WHERE b.id = ?1",
        )?
        .query_row([booking.0], |row| {
            Ok(Told {
                patron: PatronId(row.get(0)?),
                pickup: row.get(1)?,
                title: row.get(2)?,
                period: period(row, 3)?,
            })
        })
        .optional()?;
    let Some(told) = found else {
        return Ok(());
    };
    let by = Transports {
        email: true,
        sms: false,
    };
    for (transport, to) in destinations(connection, told.patron, by)? {
        let queued = insert_notice(
            connection,
            &NewNotice {
                patron: told.patron,
                kind: notice.as_str(),
                branch: told.pickup,
                transport,
                to: to.as_deref(),
            },
            at,
        )?;
        connection.execute(
            "INSERT INTO notice_bookings (notice_id, title, starts, ends, reason)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                queued,
                told.title,
                told.period.from.to_string(),
                told.period.to.to_string(),
                reason
            ],
        )?;
    }
    Ok(())
}
