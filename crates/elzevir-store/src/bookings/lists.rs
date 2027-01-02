// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages of the bookings read (docs/specs/circulation/bookings.md, items 18 to 20).

use elzevir_app::bookings::{
    Bookable, BookableException, BookingCopy, BookingFilter, BookingLine, TitleBookings,
};
use elzevir_domain::booking::BookingId;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{When, copies, lent_by_the_hour, period};
use crate::circulation_rules::read_rules;

/// The open bookings the filter leaves: first those without a copy, then by the day they begin
/// (item 18).
///
/// Koha: `circ/pendingbookings.pl`
pub(crate) fn open(
    connection: &Connection,
    filter: &BookingFilter,
) -> rusqlite::Result<Vec<BookingLine>> {
    let by = filter.by.map(|day| day.at(23, 59, 59, 0).to_string());
    connection
        .prepare_cached(
            "SELECT b.id, p.id, trim(coalesce(p.preferred_name, p.first_name, '') || ' ' || p.surname),
                    p.cardnumber, n.id, n.title, i.id, coalesce(i.barcode, ''), b.asked_item_id,
                    r.id, r.name, b.starts, b.ends, b.row_version
             FROM bookings b
             JOIN patrons p ON p.id = b.patron_id
             JOIN instances n ON n.id = b.instance_id
             JOIN branches r ON r.id = b.pickup_id
             LEFT JOIN items i ON i.id = b.item_id
             WHERE (?1 IS NULL OR b.starts <= ?1)
               AND (?2 IS NULL OR b.pickup_id = ?2)
               AND (NOT ?3 OR b.item_id IS NULL)
               AND (?4 IS NULL OR b.instance_id = ?4)
               AND (?5 IS NULL OR b.patron_id = ?5)
               AND (?6 IS NULL OR b.id = ?6)
             ORDER BY b.item_id IS NOT NULL, b.starts, b.id",
        )?
        .query_map(
            params![
                by,
                filter.pickup.map(|branch| branch.0),
                filter.without_copy,
                filter.instance.map(|instance| instance.0),
                filter.patron.map(|patron| patron.0),
                filter.booking.map(|booking| booking.0),
            ],
            |row| {
                let barcode: String = row.get(7)?;
                Ok(BookingLine {
                    booking: BookingId(row.get(0)?),
                    patron: PatronId(row.get(1)?),
                    patron_name: row.get(2)?,
                    cardnumber: row.get(3)?,
                    instance: InstanceId(row.get(4)?),
                    title: row.get(5)?,
                    item: row
                        .get::<_, Option<i64>>(6)?
                        .map(|item| (ItemId(item), barcode)),
                    asked_item: row.get::<_, Option<i64>>(8)?.map(ItemId),
                    pickup: BranchId(row.get(9)?),
                    pickup_name: row.get(10)?,
                    period: period(row, 11)?,
                    row_version: row.get(13)?,
                })
            },
        )?
        .collect()
}

/// What the page of a title's bookings says; `None` when there is no such title (item 19).
pub(crate) fn of_title(
    connection: &Connection,
    instance: InstanceId,
    when: When<'_>,
) -> rusqlite::Result<Option<TitleBookings>> {
    let Some(title) = connection
        .prepare_cached("SELECT title FROM instances WHERE id = ?1")?
        .query_row([instance.0], |row| row.get(0))
        .optional()?
    else {
        return Ok(None);
    };
    let mut named = connection.prepare_cached(
        "SELECT coalesce(i.barcode, ''), b.name
         FROM items i JOIN branches b ON b.id = i.home_branch WHERE i.id = ?1",
    )?;
    let rules = read_rules(connection)?;
    let copies = copies(connection, &rules, instance, when)?
        .into_iter()
        .map(|copy| {
            named.query_row([copy.item.0], |row| {
                Ok(BookingCopy {
                    item: copy.item,
                    barcode: row.get(0)?,
                    branch_name: row.get(1)?,
                    bookable: copy.bookable,
                    on_loan_until: copy.on_loan_until,
                    by_the_hour: lent_by_the_hour(connection, &rules, copy.item)?,
                })
            })
        })
        .collect::<rusqlite::Result<_>>()?;
    let mut bookings = open(
        connection,
        &BookingFilter {
            instance: Some(instance),
            ..BookingFilter::default()
        },
    )?;
    bookings.sort_by_key(|line| (line.period.from, line.booking));
    Ok(Some(TitleBookings {
        instance,
        title,
        copies,
        bookings,
    }))
}

/// What may be booked (item 2).
pub(crate) fn bookable(connection: &Connection) -> rusqlite::Result<Bookable> {
    Ok(Bookable {
        policies: connection
            .prepare_cached(
                "SELECT p.id, p.name, b.policy_id IS NOT NULL
                 FROM circulation_policies p LEFT JOIN booking_policies b ON b.policy_id = p.id
                 ORDER BY p.name COLLATE NAMES, p.id",
            )?
            .query_map([], |row| {
                Ok((PolicyId(row.get(0)?), row.get(1)?, row.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?,
        items: connection
            .prepare_cached(
                "SELECT i.id, coalesce(i.barcode, ''), n.title, b.bookable
                 FROM booking_items b JOIN items i ON i.id = b.item_id
                                      JOIN instances n ON n.id = i.instance_id
                 ORDER BY n.title COLLATE NAMES, i.id",
            )?
            .query_map([], |row| {
                Ok(BookableException {
                    item: ItemId(row.get(0)?),
                    barcode: row.get(1)?,
                    title: row.get(2)?,
                    bookable: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?,
    })
}
