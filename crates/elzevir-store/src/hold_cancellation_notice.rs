// SPDX-License-Identifier: GPL-3.0-or-later
//! The e-mail that tells a patron the library cancelled their hold, with the reason
//! (docs/specs/circulation/holds.md, item 24), and what the messages about holds forget
//! once they have gone.

use elzevir_app::notices::NoticeId;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::notice_destinations::{NewNotice, destinations, insert_notice};

/// Ends a hold the library cancels and, when a reason is given, tells its patron: whether a
/// notice was queued to go.
///
/// Koha: `Koha::Hold::cancel` with `cancellation_reason`.
pub(crate) fn cancel(
    connection: &Connection,
    hold: i64,
    reason: Option<&str>,
    at: &Zoned,
) -> rusqlite::Result<bool> {
    let told = match reason {
        Some(reason) => queue(connection, hold, reason, at)?,
        None => false,
    };
    crate::holds::end_hold(connection, hold, &at.to_string(), ("CANCELLED", reason))?;
    Ok(told)
}

/// Queues the notice, when the library, or the patron's branch, has saved its text; for a patron without an e-mail
/// address it is queued as failed. It comes from the patron's own branch, as in Koha.
fn queue(connection: &Connection, hold: i64, reason: &str, at: &Zoned) -> rusqlite::Result<bool> {
    let kind = NoticeTextKind::HoldCancelled.as_str();
    let found: Option<(i64, i64, String)> = connection
        .query_row(
            "SELECT h.patron_id, p.branch_id, n.title
             FROM holds h
             JOIN patrons p ON p.id = h.patron_id
             JOIN instances n ON n.id = h.instance_id
             WHERE h.id = ?1 AND (
                 EXISTS (SELECT 1 FROM notice_texts WHERE kind = ?2)
                 OR EXISTS (SELECT 1 FROM branch_notice_texts
                             WHERE kind = ?2 AND language = '' AND branch_id = p.branch_id))",
            params![hold, kind],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((patron, branch, title)) = found else {
        return Ok(false);
    };
    let mut told = false;
    let patron = PatronId(patron);
    let by = Transports {
        email: true,
        sms: false,
    };
    for (transport, to) in destinations(connection, patron, by)? {
        let notice = NewNotice {
            patron,
            kind,
            branch,
            transport,
            to: to.as_deref(),
        };
        let queued = insert_notice(connection, &notice, at)?;
        connection.execute(
            "INSERT INTO notice_cancelled_holds (notice_id, title, reason) VALUES (?1, ?2, ?3)",
            params![queued, title, reason],
        )?;
        told |= to.is_some();
    }
    Ok(told)
}

/// Whether what the notice says was forgotten, so that it cannot go again.
pub(crate) fn forgotten(connection: &Connection, notice: NoticeId) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM notices n WHERE n.id = ?1 AND (
                (n.kind = ?2 AND NOT EXISTS (
                    SELECT 1 FROM notice_cancelled_holds c WHERE c.notice_id = n.id))
                OR (n.kind IN (?3, ?4) AND NOT EXISTS (
                    SELECT 1 FROM notice_placed_holds c WHERE c.notice_id = n.id))
                OR (n.kind = ?5 AND NOT EXISTS (
                    SELECT 1 FROM notice_loan_notes c WHERE c.notice_id = n.id))
                OR (n.kind IN (?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 'OVERDUE') AND NOT EXISTS (
                    SELECT 1 FROM notice_items c WHERE c.notice_id = n.id))
                OR (n.kind LIKE 'ILL\\_%' ESCAPE '\\' AND NOT EXISTS (
                    SELECT 1 FROM notice_requests c WHERE c.notice_id = n.id))
                OR (n.kind LIKE 'BOOKING\\_%' ESCAPE '\\' AND NOT EXISTS (
                    SELECT 1 FROM notice_bookings c WHERE c.notice_id = n.id))
                OR (n.kind LIKE 'WORK\\_%' ESCAPE '\\' AND NOT EXISTS (
                    SELECT 1 FROM notice_works c WHERE c.notice_id = n.id))))",
        params![
            notice.0,
            NoticeTextKind::HoldCancelled.as_str(),
            NoticeTextKind::HoldPlaced.as_str(),
            NoticeTextKind::HoldPlacedToLibrary.as_str(),
            NoticeTextKind::LoanNote.as_str(),
            // These say it by their Items, which leave them when the patron asks to
            // forget the loan or the hold (lgpd.md, item 39a).
            NoticeTextKind::Advance.as_str(),
            NoticeTextKind::Due.as_str(),
            NoticeTextKind::AutoRenewal.as_str(),
            NoticeTextKind::Checkout.as_str(),
            NoticeTextKind::Checkin.as_str(),
            NoticeTextKind::Renewed.as_str(),
            NoticeTextKind::Hold.as_str(),
            NoticeTextKind::HoldReminder.as_str(),
            NoticeTextKind::AskedBack.as_str()
        ],
        |row| row.get(0),
    )
}

/// Forgets what a notice said once it has gone. One that failed keeps it, to go again after
/// the patron's address is corrected (item 24d; notices.md, item 45;
/// renewal-and-hold-placed-notices.md, item 6).
pub(crate) fn forget_sent(connection: &Connection, notice: NoticeId) -> rusqlite::Result<()> {
    for sql in [
        "DELETE FROM notice_cancelled_holds WHERE notice_id = ?1",
        "DELETE FROM notice_placed_holds WHERE notice_id = ?1",
        "DELETE FROM notice_loan_notes WHERE notice_id = ?1",
        "DELETE FROM notice_requests WHERE notice_id = ?1",
        "DELETE FROM notice_bookings WHERE notice_id = ?1",
        "DELETE FROM notice_works WHERE notice_id = ?1",
    ] {
        connection.prepare_cached(sql)?.execute([notice.0])?;
    }
    Ok(())
}

/// Forgets what the patron's pending and failed notices say, when the patron is anonymized: without
/// their address they never go (docs/specs/circulation/lgpd.md, item 4).
pub(crate) fn forget_patron(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    for sql in [
        "DELETE FROM notice_cancelled_holds
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)",
        "DELETE FROM notice_placed_holds
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)",
        "DELETE FROM notice_loan_notes
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)",
        "DELETE FROM notice_requests
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)",
        "DELETE FROM notice_bookings
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)",
        "DELETE FROM notice_works
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)",
    ] {
        connection.execute(sql, [patron.0])?;
    }
    Ok(())
}
