// SPDX-License-Identifier: GPL-3.0-or-later
//! The books of ours that go to a partner library and come back
//! (docs/specs/circulation/interlibrary-loan.md, section 5).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::interlibrary::requests::{CameBack, RequestId, RequestRefusal, Sending, Sent};
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::checkout::Alert;
use elzevir_domain::circulation::chosen_due;
use elzevir_domain::interlibrary::RequestState;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::requests::{Failed, refused, storage};
use crate::cached::CachedStatements;
use crate::loans::{Confirmation, ToPartner};
use crate::returns::moment;
use crate::{CommandFailed, WriteTx};

/// Whether `item` is with a partner.
pub(crate) fn is_away(connection: &Connection, item: ItemId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM interlibrary_sendings
                            WHERE item_id = ?1 AND ended_at IS NULL)",
        )?
        .query_row([item.0], |row| row.get(0))
}

/// Our book that went for `request`.
pub(super) fn sent(connection: &Connection, request: RequestId) -> rusqlite::Result<Option<Sent>> {
    connection
        .prepare_cached(
            "SELECT s.barcode, n.title, s.sent_at, s.due, s.ended_at IS NULL
             FROM interlibrary_sendings s LEFT JOIN items i ON i.id = s.item_id
             LEFT JOIN instances n ON n.id = i.instance_id WHERE s.request_id = ?1",
        )?
        .query_row([request.0], |row| {
            Ok(Sent {
                barcode: row.get(0)?,
                title: row.get(1)?,
                sent_on: moment(row, 2)?.date(),
                due_on: moment(row, 3)?.date(),
                away: row.get(4)?,
            })
        })
        .optional()
}

/// Our book goes from `branch` to the partner, by the rules of the desk (items 41 to 43).
///
/// Koha: `C4::Circulation::AddIssue`, for a patron of the category `ILLPartnerCode`.
pub(super) fn send(
    tx: &WriteTx<'_>,
    (request, branch): (RequestId, BranchId),
    sending: &Sending,
    at: &Zoned,
) -> Result<(ItemId, Vec<Alert>), Failed> {
    let connection = tx.connection();
    let until = sending
        .until
        .ok_or_else(|| refused(RequestRefusal::NoReturnDay))?;
    let due = end_of(until, at)?;
    let policy = tx.circulation_policy()?;
    if not_ours(connection, &sending.barcode, at.date()).map_err(storage)? {
        return Err(refused(RequestRefusal::NotOurs));
    }
    let asked = ToPartner {
        barcode: &sending.barcode,
        desk: branch,
        at,
        agreed: Confirmation {
            confirmed: sending.confirmed,
            exception: sending.exception.as_ref(),
            desk: branch,
            actor: tx.actor(),
            own_debt: false,
        },
    };
    let (item, alerts) =
        crate::loans::send(connection, &asked, &policy).map_err(|failed| match failed {
            CommandFailed::Rejected(WriteRefusal::Circulation(refusal)) => {
                refused(RequestRefusal::NotLent(Box::new(refusal)))
            }
            other => other,
        })?;
    // Taken up again after a book was lost there, a request has another one.
    connection
        .execute_cached(
            "DELETE FROM interlibrary_sendings WHERE request_id = ?1",
            params![request.0],
        )
        .map_err(storage)?;
    connection
        .execute_cached(
            "INSERT INTO interlibrary_sendings (request_id, item_id, barcode, sent_at, due)
             SELECT ?1, id, coalesce(barcode, ''), ?3, ?4 FROM items WHERE id = ?2",
            params![request.0, item.0, at.to_string(), due.to_string()],
        )
        .map_err(storage)?;
    Ok((item, alerts))
}

/// The end of `day`, which has not passed.
fn end_of(day: Date, at: &Zoned) -> Result<Zoned, Failed> {
    if day < at.date() {
        return Err(refused(RequestRefusal::PastDay(day)));
    }
    chosen_due(day, at).map_err(|_| refused(RequestRefusal::PastDay(day)))
}

/// Whether the barcode is of a book another partner lent us.
fn not_ours(connection: &Connection, barcode: &str, today: Date) -> rusqlite::Result<bool> {
    match crate::loans::find_item(connection, barcode.trim(), today)? {
        Some(item) => Ok(super::lent(connection, ItemId(item.id))?.is_some()),
        None => Ok(false),
    }
}

/// We want our book back on another day (item 46).
pub(super) fn want_back(
    connection: &Connection,
    request: RequestId,
    day: Option<Date>,
) -> Result<(), Failed> {
    let day = day.ok_or_else(|| refused(RequestRefusal::NoReturnDay))?;
    let kept = connection
        .query_row_cached(
            "SELECT due FROM interlibrary_sendings WHERE request_id = ?1 AND ended_at IS NULL",
            params![request.0],
            |row| moment(row, 0),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(RequestRefusal::NoBook))?;
    let due = chosen_due(day, &kept).map_err(|_| refused(RequestRefusal::PastDay(day)))?;
    connection
        .execute_cached(
            "UPDATE interlibrary_sendings SET due = ?2 WHERE request_id = ?1",
            params![request.0, due.to_string()],
        )
        .map_err(storage)?;
    Ok(())
}

/// The desk at `branch` read `item`: when it was with a partner it is back, and its request
/// ends (item 45).
pub(crate) fn came_back(
    connection: &Connection,
    item: ItemId,
    (branch, at): (BranchId, &Zoned),
) -> rusqlite::Result<Option<CameBack>> {
    let found = connection
        .prepare_cached(
            "SELECT s.request_id, l.name, s.due FROM interlibrary_sendings s
             JOIN interlibrary_requests r ON r.id = s.request_id
             JOIN partner_libraries l ON l.id = r.partner_id
             WHERE s.item_id = ?1 AND s.ended_at IS NULL",
        )?
        .query_row([item.0], |row| {
            Ok((RequestId(row.get(0)?), row.get(1)?, moment(row, 2)?))
        })
        .optional()?;
    let Some((request, partner, due)) = found else {
        return Ok(None);
    };
    connection
        .prepare_cached(
            "UPDATE interlibrary_sendings SET ended_at = ?2, ended_branch = ?3
             WHERE request_id = ?1",
        )?
        .execute(params![request.0, at.to_string(), branch.0])?;
    connection
        .prepare_cached(
            "UPDATE interlibrary_requests SET state = ?2, finished_on = ?3,
                    row_version = row_version + 1 WHERE id = ?1",
        )?
        .execute(params![
            request.0,
            RequestState::CameBack.as_str(),
            at.date().to_string()
        ])?;
    Ok(Some(CameBack {
        request,
        partner,
        late_since: Some(due.date()).filter(|due| *due < at.date()),
    }))
}

/// When `item` came back from a partner for the last time, and to which branch.
pub(crate) fn last_back(
    connection: &Connection,
    item: ItemId,
) -> rusqlite::Result<Option<(Zoned, BranchId)>> {
    connection
        .prepare_cached(
            "SELECT ended_at, ended_branch FROM interlibrary_sendings
             WHERE item_id = ?1 AND ended_branch IS NOT NULL ORDER BY request_id DESC LIMIT 1",
        )?
        .query_row([item.0], |row| Ok((moment(row, 0)?, BranchId(row.get(1)?))))
        .optional()
}

/// The partner will not give our book back: the Item is lost, and nobody has it (item 47).
/// One the library deleted meanwhile stays deleted.
pub(super) fn lose(
    tx: &WriteTx<'_>,
    request: RequestId,
    at: &Zoned,
) -> Result<Option<ItemId>, Failed> {
    let connection = tx.connection();
    let policy = tx.circulation_policy()?;
    let item = connection
        .query_row_cached(
            "SELECT s.item_id, i.lost FROM interlibrary_sendings s
             JOIN items i ON i.id = s.item_id WHERE s.request_id = ?1",
            params![request.0],
            |row| Ok((ItemId(row.get(0)?), row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(storage)?;
    connection
        .execute_cached(
            "UPDATE interlibrary_sendings SET ended_at = ?2 WHERE request_id = ?1",
            params![request.0, at.to_string()],
        )
        .map_err(storage)?;
    if let Some((item, lost)) = item {
        // The status the library gave it already stays.
        crate::return_claims::set_lost(connection, item, lost.max(1), &at.to_string())
            .map_err(storage)?;
        crate::item_status::declare_lost(connection, item, None, (at, &policy)).map_err(storage)?;
    }
    Ok(item.map(|(item, _)| item))
}
