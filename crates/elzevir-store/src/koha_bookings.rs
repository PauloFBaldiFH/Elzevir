// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's bookings and what may be booked
//! (docs/specs/migration/koha-circulation.md, items 30 to 34).

use elzevir_app::koha_migration::{
    KohaBooking, KohaBookingEnd, KohaCirculationBatch, KohaCirculationMigrated,
};
use elzevir_domain::booking::{BookedPeriod, BookingId};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::StoreError;
use crate::koha_circulation::{Found, branch, instance, item, patron};
use crate::places::{Coded, by_code};

/// Item 33: the item types and the Items for booking. What the library already chose stays.
pub(crate) fn add_bookable(
    connection: &Connection,
    batch: &KohaCirculationBatch,
    done: &mut KohaCirculationMigrated,
) -> Result<(), StoreError> {
    for code in &batch.bookable_types {
        if let Some(policy) = by_code(connection, Coded::Policy, code)? {
            done.bookable += connection.execute(
                "INSERT OR IGNORE INTO booking_policies (policy_id) VALUES (?1)",
                [policy],
            )?;
        }
    }
    for (koha, bookable) in &batch.bookable_items {
        if let Ok(item) = item(connection, koha)? {
            done.bookable += connection.execute(
                "INSERT OR IGNORE INTO booking_items (item_id, bookable) VALUES (?1, ?2)",
                params![item, bookable],
            )?;
        }
    }
    Ok(())
}

/// Items 31 and 32: each booking once, by its `booking_id`.
pub(crate) fn add_bookings(
    connection: &Connection,
    bookings: &[KohaBooking],
    done: &mut KohaCirculationMigrated,
) -> Result<(), StoreError> {
    for booking in bookings {
        let known = connection
            .prepare_cached("SELECT 1 FROM koha_booking_keys WHERE booking_id = ?1")?
            .exists([number(booking)])?;
        if known {
            done.bookings_existing += 1;
            continue;
        }
        match add(connection, booking)? {
            Err(why) => done.bookings_left.push((booking.booking_id, why)),
            Ok(()) if booking.end.is_some() => done.bookings_ended += 1,
            Ok(()) => done.bookings += 1,
        }
    }
    Ok(())
}

fn number(booking: &KohaBooking) -> i64 {
    i64::try_from(booking.booking_id).unwrap_or(i64::MAX)
}

/// Adds the booking for the Item it has: Koha does not say whether any copy was asked for, and
/// never changes the Item. One that ended goes on to those that did, with its patron only when
/// they keep a reading history, as the ended holds.
fn add(connection: &Connection, booking: &KohaBooking) -> Result<Found<()>, StoreError> {
    let patron = match patron(connection, booking.borrowernumber)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let instance = match instance(connection, booking.biblionumber)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let item = match item(connection, &booking.item)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let pickup = match branch(connection, &booking.pickup)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let period = BookedPeriod::days(booking.first, booking.last);
    connection.execute(
        "INSERT INTO bookings (patron_id, instance_id, asked_item_id, item_id, pickup_id, starts,
                               ends, made_at)
         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7)",
        params![
            patron,
            instance,
            item,
            pickup,
            period.from.to_string(),
            period.to.to_string(),
            booking.made_at
        ],
    )?;
    let id = connection.last_insert_rowid();
    connection.execute(
        "INSERT INTO koha_booking_keys (booking_id, local_id) VALUES (?1, ?2)",
        [number(booking), id],
    )?;
    let Some((at, end)) = &booking.end else {
        return Ok(Ok(()));
    };
    let (outcome, reason) = match end {
        KohaBookingEnd::Collected => ("collected", None),
        KohaBookingEnd::Cancelled { reason } => ("cancelled", reason.as_deref()),
        KohaBookingEnd::NotCollected => ("not_collected", None),
    };
    crate::bookings::end(connection, BookingId(id), (outcome, reason, None), at)?;
    let keeps: Option<bool> = connection
        .prepare_cached("SELECT reading_history FROM patrons WHERE id = ?1")?
        .query_row([patron], |row| row.get(0))
        .optional()?;
    if keeps != Some(true) {
        connection.execute(
            "UPDATE ended_bookings SET patron_id = NULL WHERE id = ?1",
            [id],
        )?;
    }
    Ok(Ok(()))
}

/// The open bookings that came from Koha, by `booking_id`: the patron's `borrowernumber` and the
/// days (docs/specs/migration/koha-verification.md).
pub(crate) fn found(
    connection: &Connection,
) -> Result<std::collections::BTreeMap<u64, elzevir_app::koha_verify::FoundBooking>, StoreError> {
    let found = connection
        .prepare(
            "SELECT k.booking_id, b.starts, b.ends,
                    (SELECT koha_key FROM koha_keys WHERE kind = 2 AND local_id = b.patron_id)
             FROM koha_booking_keys k LEFT JOIN bookings b ON b.id = k.local_id",
        )?
        .query_map([], |row| {
            let day = |at: usize| {
                row.get::<_, Option<String>>(at)
                    .map(|text| text.and_then(|text| text.get(..10).map(str::to_owned)))
            };
            let number: i64 = row.get(0)?;
            Ok((
                number.unsigned_abs(),
                elzevir_app::koha_verify::FoundBooking {
                    days: day(1)?.zip(day(2)?),
                    borrowernumber: row.get(3)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}
