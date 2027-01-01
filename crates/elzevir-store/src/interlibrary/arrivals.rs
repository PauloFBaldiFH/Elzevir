// SPDX-License-Identifier: GPL-3.0-or-later
//! The book a partner library lent, while it is here
//! (docs/specs/circulation/interlibrary-loan.md, section 4).

use elzevir_app::catalog::{NativeItem, NewRecord, RecordItems};
use elzevir_app::interlibrary::requests::{
    Arrival, Arrived, PartnerBook, Place, RequestField, RequestId, RequestRefusal, WorkAsked,
};
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult};
use elzevir_app::items::ItemFields;
use elzevir_app::order_record::ShortRecord;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId, WorkId, isbn13};
use elzevir_domain::circulation::chosen_due;
use elzevir_domain::patron::PatronId;
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::request_reads::{a_day_at, day_at, place, place_at};
use super::requests::{Failed, Kept, refused, storage};
use crate::cached::CachedStatements;
use crate::{StoreError, WriteTx};

/// What the desk needs to know of an Item that is not ours.
pub(crate) struct Lent {
    /// Whom it came for; `None` once they were forgotten.
    pub(crate) asker: Option<PatronId>,
    /// The day the partner wants it back.
    wanted_back: Option<Date>,
}

impl Lent {
    /// The end of the day the partner wants it back, in the time zone of `at`. One that the
    /// calendar does not have is as if nobody had said it.
    pub(crate) fn wanted_back(&self, at: &Zoned) -> Option<Zoned> {
        self.wanted_back.and_then(|day| chosen_due(day, at).ok())
    }
}

/// What is known of `item` when a partner library lent it.
pub(crate) fn lent(connection: &Connection, item: ItemId) -> rusqlite::Result<Option<Lent>> {
    connection
        .prepare_cached(
            "SELECT r.patron_id, a.wanted_back FROM interlibrary_arrivals a
             JOIN interlibrary_requests r ON r.id = a.request_id WHERE a.item_id = ?1",
        )?
        .query_row([item.0], |row| {
            Ok(Lent {
                asker: row.get::<_, Option<i64>>(0)?.map(PatronId),
                wanted_back: day_at(row, 1)?,
            })
        })
        .optional()
}

/// The end of the day the partner that lent `item` wants it back.
pub(crate) fn wanted_back(
    connection: &Connection,
    item: ItemId,
    at: &Zoned,
) -> rusqlite::Result<Option<Zoned>> {
    Ok(lent(connection, item)?.and_then(|lent| lent.wanted_back(at)))
}

/// `item`, when it is the book of a partner, with where it is now (item 38).
pub(crate) fn at_the_desk(
    connection: &Connection,
    item: ItemId,
) -> rusqlite::Result<Option<PartnerBook>> {
    book(connection, (Some(item.0), None))
}

/// The same, for the record `instance`.
pub(super) fn lender(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Option<PartnerBook>> {
    book(connection, (None, Some(instance.0)))
}

fn book(
    connection: &Connection,
    (item, instance): (Option<i64>, Option<i64>),
) -> rusqlite::Result<Option<PartnerBook>> {
    connection
        .prepare_cached(concat!(
            "SELECT r.id, l.name, ",
            place!(),
            " FROM interlibrary_arrivals b
             JOIN interlibrary_requests r ON r.id = b.request_id
             JOIN partner_libraries l ON l.id = r.partner_id WHERE b.item_id = ?1 OR b.instance_id = ?2"
        ))?
        .query_row([item, instance], |row| {
            Ok(PartnerBook {
                request: RequestId(row.get(0)?),
                partner: row.get(1)?,
                place: place_at(row, 2)?.unwrap_or(Place::Back),
            })
        })
        .optional()
}

/// Whether `instance` is the record of a book of a partner.
pub(crate) fn of_partner(connection: &Connection, instance: InstanceId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM interlibrary_arrivals WHERE instance_id = ?1)",
        )?
        .query_row([instance.0], |row| row.get(0))
}

/// Whether `block`, a Work or an Instance, has the book of a partner. It is never mixed with
/// what is ours: neither merged nor moved (item 33).
pub(crate) fn not_ours(connection: &Connection, block: EntityRef) -> Result<bool, StoreError> {
    Ok(connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM interlibrary_arrivals a
                            JOIN instances i ON i.id = a.instance_id
                            WHERE (?1 = 'instance' AND i.id = ?2)
                               OR (?1 = 'work' AND i.work_id = ?2))",
        )?
        .query_row(
            params![
                match block.entity {
                    EntityKind::Work => "work",
                    EntityKind::Instance => "instance",
                    _ => "",
                },
                block.id
            ],
            |row| row.get(0),
        )?)
}

/// The book that arrived for `request`.
pub(super) fn arrived(
    connection: &Connection,
    request: RequestId,
) -> rusqlite::Result<Option<Arrived>> {
    connection
        .prepare_cached(
            "SELECT a.barcode, a.item_id, a.instance_id, a.received_on, a.wanted_back,
                    (SELECT substr(l.due, 1, 10) FROM loans l WHERE l.item_id = a.item_id)
             FROM interlibrary_arrivals a WHERE a.request_id = ?1",
        )?
        .query_row([request.0], |row| {
            Ok(Arrived {
                barcode: row.get(0)?,
                item: row.get::<_, Option<i64>>(1)?.map(ItemId),
                instance: row.get::<_, Option<i64>>(2)?.map(InstanceId),
                received_on: a_day_at(row, 3)?,
                wanted_back: day_at(row, 4)?,
                due_on: day_at(row, 5)?,
            })
        })
        .optional()
}

/// The record of what was asked for, hidden from the public, with its one Item (item 32).
fn record(
    work: &WorkAsked,
    branch: BranchId,
    (barcode, policy): (&str, PolicyId),
    on: Date,
) -> Result<NewRecord, Failed> {
    let short = ShortRecord {
        title: work.title.clone(),
        author: work.author.clone(),
        // What a person wrote as the number may be an ISSN, or no number at all.
        isbn: isbn13(&work.number).unwrap_or_default(),
        publisher: work.publisher.clone(),
        year: work.year.clone(),
        edition: work.edition.clone(),
        ..ShortRecord::default()
    };
    // The texts of a request are shorter than those of a record, so only a title that no
    // record takes is left.
    let mut record = short
        .record()
        .map_err(|_| refused(RequestRefusal::BadText(RequestField::Title)))?;
    record.instance.opac_hidden = true;
    record.items = RecordItems::Native {
        native: vec![NativeItem {
            acquired_on: Some(on.to_string()),
            fields: ItemFields {
                barcode: Some(barcode.to_owned()),
                inventory_number: None,
                home_branch: branch,
                holding_branch: branch,
                policy,
                call_number: None,
                location: None,
                collection: None,
                copy_number: None,
                price: None,
            },
            description: Description::default(),
        }],
    };
    Ok(record)
}

/// Writes down the book that arrived: its record, its Item, and that it is not ours
/// (items 31 and 32).
///
/// Koha: `C4::Circulation::add_illrequest_biblio`, `Koha::ILL::Backend::Standard::receive`.
pub(super) fn receive(
    tx: &WriteTx<'_>,
    kept: &Kept,
    (work, branch): (&WorkAsked, BranchId),
    arrival: &Arrival,
    on: Date,
) -> Result<(), Failed> {
    let connection = tx.connection();
    let barcode = arrival.checked_barcode().map_err(refused)?;
    let holder: Option<String> = connection
        .query_row_cached(
            "SELECT n.title FROM items t JOIN instances n ON n.id = t.instance_id
             WHERE t.barcode = ?1",
            params![barcode],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    if let Some(title) = holder {
        return Err(refused(RequestRefusal::BarcodeTaken { title }));
    }
    let known: bool = connection
        .query_row_cached(
            "SELECT EXISTS (SELECT 1 FROM circulation_policies WHERE id = ?1)",
            params![arrival.policy.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !known {
        return Err(refused(RequestRefusal::UnknownPolicy));
    }
    let record = record(work, branch, (&barcode, arrival.policy), on)?;
    let (_, instance, items) = crate::catalog::add_record_parts(connection, &record)?;
    connection
        .execute_cached(
            "INSERT INTO interlibrary_arrivals
                 (request_id, item_id, instance_id, barcode, received_on, wanted_back)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (request_id) DO UPDATE SET
                 item_id = excluded.item_id, instance_id = excluded.instance_id,
                 barcode = excluded.barcode, received_on = excluded.received_on,
                 wanted_back = excluded.wanted_back",
            params![
                kept.id.0,
                items.first().map(|item| item.0),
                instance.0,
                barcode,
                on.to_string(),
                arrival.wanted_back.map(|day| day.to_string())
            ],
        )
        .map_err(storage)?;
    // After the row above, so that no search of the public ever finds it.
    crate::catalog::reindex(tx, instance)?;
    Ok(())
}

/// Keeps the day the partner wants its book back (item 37).
pub(super) fn want_back(
    connection: &Connection,
    request: RequestId,
    day: Option<Date>,
) -> Result<(), Failed> {
    let changed = connection
        .execute_cached(
            "UPDATE interlibrary_arrivals SET wanted_back = ?2 WHERE request_id = ?1",
            params![request.0, day.map(|day| day.to_string())],
        )
        .map_err(storage)?;
    if changed == 0 {
        return Err(refused(RequestRefusal::NoBook));
    }
    Ok(())
}

/// Takes the book of the partner off the catalog: its Item and its record go to the bin
/// (items 39 and 40). A record somebody gave another Item to stays with it.
///
/// Koha: `C4::Circulation`, `Koha::Illrequest::_delete`, which leaves the Item there.
pub(super) fn take_off(tx: &WriteTx<'_>, request: RequestId) -> Result<(), Failed> {
    let connection = tx.connection();
    let Some(book) = arrived(connection, request).map_err(storage)? else {
        return Ok(());
    };
    // From now on it is as any other, which the catalog lets go.
    connection
        .execute_cached(
            "UPDATE interlibrary_arrivals SET item_id = NULL, instance_id = NULL
             WHERE request_id = ?1",
            params![request.0],
        )
        .map_err(storage)?;
    if let Some(item) = book.item {
        for outcome in crate::item_deletion::delete_each(tx, &[item])? {
            if let DeletedResult::Refused(reason) = outcome.result {
                return Err(refused(match reason {
                    DeleteRefusal::OnLoan => RequestRefusal::BookLent,
                    DeleteRefusal::InTransit => RequestRefusal::BookOnTheWay,
                    DeleteRefusal::OtherBranch => RequestRefusal::OtherBranch,
                    DeleteRefusal::FillsHold
                    | DeleteRefusal::HasHolds
                    | DeleteRefusal::Linked
                    | DeleteRefusal::LastItemForHold
                    | DeleteRefusal::InKit
                    | DeleteRefusal::Booked
                    | DeleteRefusal::OfPartner => RequestRefusal::BookStays,
                }));
            }
        }
    }
    let alone: Option<i64> = connection
        .query_row_cached(
            "SELECT n.work_id FROM instances n
             WHERE n.id = ?1 AND NOT EXISTS (SELECT 1 FROM items WHERE instance_id = n.id)",
            params![book.instance.map(|instance| instance.0)],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    if let Some((instance, work)) = book.instance.zip(alone) {
        if crate::instance_deletion::first_keep(connection, instance)?.is_some() {
            return Err(refused(RequestRefusal::BookStays));
        }
        crate::instance_deletion::delete_instance(tx, instance, WorkId(work))?;
    }
    Ok(())
}
