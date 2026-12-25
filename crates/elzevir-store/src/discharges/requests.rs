// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.ask_discharge`, `circ.withdraw_discharge_request` and
//! `circ.decline_discharge_request`, the list of what waits, and what a code confirms
//! (docs/specs/circulation/discharge.md, items 20 to 23b).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::discharges::{
    AskDischarge, ConfirmedDischarge, DeclineDischarge, DeclinedRequest, DischargeId,
    DischargeRefusal, DischargeRequest, IssueDischarge, PatronRequests, REQUESTS_PER_PAGE,
    Recorded, WaitingDischarge, WaitingDischarges, WithdrawDischarge,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::discharge::{DischargeCode, DischargeKind, discharge_obstacles, initials};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{facts, may_issue, refused, storage, unknown, write};
use crate::CommandFailed;
use crate::returns::moment;
use crate::writer::WriteTx;

type Applied = Result<DischargeId, CommandFailed<WriteRefusal>>;

/// Leaves a request waiting, or issues it when the library chose that for "on the date"
/// (items 21 and 22).
///
/// Koha: `Koha::Patron::Discharge::request`
pub(super) fn ask(tx: &WriteTx<'_>, asked: &AskDischarge) -> Applied {
    may_issue(tx, asked.patron)?;
    let connection = tx.connection();
    let waits = of_patron(connection, asked.patron)
        .map_err(storage)?
        .waiting;
    if let Some(waits) = waits {
        return Err(refused(DischargeRefusal::AskedAlready {
            on: waits.asked.date(),
        }));
    }
    connection
        .execute(
            "INSERT INTO patron_discharges (patron_id, kind, requested_at, requested_by)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                asked.patron.0,
                asked.kind.as_str(),
                asked.at.to_string(),
                tx.actor(),
            ],
        )
        .map_err(storage)?;
    let id = DischargeId(connection.last_insert_rowid());
    if asked.kind == DischargeKind::Closing
        || !tx.circulation_policy()?.discharge_on_date_at_once().value
    {
        return Ok(id);
    }
    let desk = match asked.desk {
        Some(desk) => desk,
        None => home(connection, asked.patron).map_err(storage)?,
    };
    let issue = IssueDischarge {
        patron: asked.patron,
        desk,
        at: asked.at.clone(),
    };
    let id = write(tx, &issue, asked.kind).map_err(storage)?;
    // No person issued it: the statement does not name who only recorded the request.
    connection
        .execute(
            "UPDATE patron_discharges SET issued_by = NULL WHERE id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    Ok(id)
}

/// The patron's own branch.
fn home(connection: &Connection, patron: PatronId) -> rusqlite::Result<BranchId> {
    connection
        .prepare_cached("SELECT branch_id FROM patrons WHERE id = ?1")?
        .query_row([patron.0], |row| row.get(0).map(BranchId))
}

/// Ends the request as withdrawn.
pub(super) fn withdraw(tx: &WriteTx<'_>, asked: &WithdrawDischarge) -> Applied {
    let ended = tx
        .connection()
        .execute(
            "UPDATE patron_discharges SET closed_as = 'withdrawn', closed_at = ?3
             WHERE id = ?1 AND patron_id = ?2 AND issued_at IS NULL AND closed_at IS NULL",
            params![asked.request.0, asked.patron.0, asked.at.to_string()],
        )
        .map_err(storage)?;
    if ended == 0 {
        return Err(refused(DischargeRefusal::NotWaiting));
    }
    Ok(asked.request)
}

/// Ends the request as declined, with the reason the patron reads (item 21a).
pub(super) fn decline(tx: &WriteTx<'_>, asked: &DeclineDischarge) -> Applied {
    let reason = asked.checked_reason().map_err(refused)?;
    let ended = tx
        .connection()
        .execute(
            "UPDATE patron_discharges
             SET closed_as = 'declined', closed_at = ?3, closed_by = ?4, closed_reason = ?5
             WHERE id = ?1 AND patron_id = ?2 AND issued_at IS NULL AND closed_at IS NULL",
            params![
                asked.request.0,
                asked.patron.0,
                asked.at.to_string(),
                tx.actor(),
                reason,
            ],
        )
        .map_err(storage)?;
    if ended == 0 {
        return Err(refused(DischargeRefusal::NotWaiting));
    }
    Ok(asked.request)
}

fn kind(row: &Row<'_>, column: usize) -> rusqlite::Result<DischargeKind> {
    let name: String = row.get(column)?;
    DischargeKind::from_name(&name).ok_or_else(|| unknown(column, &name))
}

/// A request from the columns `id`, `kind`, `requested_at`, `requested_by` and the login.
fn request(row: &Row<'_>) -> rusqlite::Result<DischargeRequest> {
    Ok(DischargeRequest {
        id: DischargeId(row.get(0)?),
        kind: kind(row, 1)?,
        asked: moment(row, 2)?,
        recorded: match row.get::<_, Option<i64>>(3)? {
            Some(_) => Recorded::AtDesk(row.get(4)?),
            None => Recorded::ByPatron,
        },
    })
}

/// The request that waits, or the last one, declined, while nothing came after it.
pub(super) fn of_patron(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<PatronRequests> {
    let waiting = connection
        .prepare_cached(
            "SELECT d.id, d.kind, d.requested_at, d.requested_by, s.login
             FROM patron_discharges d LEFT JOIN staff_accounts s ON s.id = d.requested_by
             WHERE d.patron_id = ?1 AND d.issued_at IS NULL AND d.closed_at IS NULL",
        )?
        .query_row([patron.0], request)
        .optional()?;
    let declined = connection
        .prepare_cached(
            "SELECT d.kind, d.closed_at, coalesce(d.closed_reason, '')
             FROM patron_discharges d
             WHERE d.id = (SELECT max(id) FROM patron_discharges WHERE patron_id = ?1)
               AND d.closed_as = 'declined'",
        )?
        .query_row([patron.0], |row| {
            Ok(DeclinedRequest {
                kind: kind(row, 0)?,
                at: moment(row, 1)?,
                reason: row.get(2)?,
            })
        })
        .optional()?;
    Ok(PatronRequests { waiting, declined })
}

/// How many requests wait of the patrons of the branches in `sight`
/// (`patron_sight::branches`).
pub(super) fn count(connection: &Connection, sight: Option<&str>) -> rusqlite::Result<usize> {
    let waiting: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM patron_discharges d JOIN patrons p ON p.id = d.patron_id
             WHERE d.issued_at IS NULL AND d.closed_at IS NULL
               AND (?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1)))",
        )?
        .query_row([sight], |row| row.get(0))?;
    // A count is never negative.
    Ok(usize::try_from(waiting).unwrap_or(0))
}

/// A page of the requests that wait, oldest first, with what stops each one now.
pub(super) fn waiting(
    connection: &Connection,
    sight: Option<&str>,
    page: usize,
) -> rusqlite::Result<WaitingDischarges> {
    let skipped = page.saturating_sub(1).saturating_mul(REQUESTS_PER_PAGE);
    let mut statement = connection.prepare_cached(
        "SELECT d.id, d.kind, d.requested_at, d.requested_by, s.login, p.id,
                coalesce(p.preferred_name, p.first_name), p.surname, p.cardnumber
         FROM patron_discharges d
         JOIN patrons p ON p.id = d.patron_id
         LEFT JOIN staff_accounts s ON s.id = d.requested_by
         WHERE d.issued_at IS NULL AND d.closed_at IS NULL
           AND (?3 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?3)))
         ORDER BY d.id LIMIT ?1 OFFSET ?2",
    )?;
    let [most, skipped] =
        [REQUESTS_PER_PAGE, skipped].map(|size| i64::try_from(size).unwrap_or(i64::MAX));
    let rows = statement
        .query_map(params![most, skipped, sight], |row| {
            let patron = PatronId(row.get(5)?);
            let first: Option<String> = row.get(6)?;
            let surname: String = row.get(7)?;
            Ok(WaitingDischarge {
                request: request(row)?,
                patron,
                name: full(first.as_deref(), &surname),
                cardnumber: row.get(8)?,
                obstacles: discharge_obstacles(&facts(connection, patron)?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(WaitingDischarges {
        total: count(connection, sight)?,
        rows,
    })
}

pub(super) fn full(first: Option<&str>, surname: &str) -> String {
    match first {
        Some(first) => format!("{first} {surname}"),
        None => surname.to_owned(),
    }
}

/// What `code` confirms: a statement in force, of a patron still in the library's records
/// (item 23). The name does not leave storage.
pub(super) fn confirm(
    connection: &Connection,
    code: &DischargeCode,
) -> rusqlite::Result<Option<ConfirmedDischarge>> {
    connection
        .prepare_cached(
            "SELECT d.kind, d.issued_at, b.name, coalesce(p.preferred_name, p.first_name),
                    p.surname
             FROM patron_discharges d
             JOIN patrons p ON p.id = d.patron_id
             LEFT JOIN branches b ON b.id = d.branch_id
             WHERE d.code = ?1 AND d.issued_at IS NOT NULL AND d.reversed_at IS NULL
               AND p.anonymized_at IS NULL",
        )?
        .query_row([code.as_str()], |row| {
            let first: Option<String> = row.get(3)?;
            let surname: String = row.get(4)?;
            Ok(ConfirmedDischarge {
                kind: kind(row, 0)?,
                issued: moment(row, 1)?,
                branch: row.get(2)?,
                initials: initials(&full(first.as_deref(), &surname)),
            })
        })
        .optional()
}
