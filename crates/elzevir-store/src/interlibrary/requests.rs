// SPDX-License-Identifier: GPL-3.0-or-later
//! What is done to a request between libraries, inside the writer's transaction
//! (docs/specs/circulation/interlibrary-loan.md, section 3).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::interlibrary::InterlibraryRefusal;
use elzevir_app::interlibrary::partners::{Partner, PartnerId};
use elzevir_app::interlibrary::requests::{
    Act, Asker, RequestCommand, RequestDetails, RequestField, RequestId, RequestRefusal, WorkAsked,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary::{
    Direction, RequestKind, RequestState, Step, after, first_state,
};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::request_reads::{direction_at, kind_at, state_at};
use crate::cached::CachedStatements;
use crate::items_apart::kept_to;
use crate::{CommandFailed, StoreError, WriteTx};

pub(super) type Failed = CommandFailed<WriteRefusal>;

pub(super) const fn refused(refusal: RequestRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Interlibrary(InterlibraryRefusal::Request(
        refusal,
    )))
}

pub(super) fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

pub(super) const fn direction_name(direction: Direction) -> &'static str {
    match direction {
        Direction::Ours => "ours",
        Direction::Theirs => "theirs",
    }
}

pub(super) const fn kind_name(kind: RequestKind) -> &'static str {
    match kind {
        RequestKind::Loan => "loan",
        RequestKind::Copy => "copy",
    }
}

/// Applies one command.
pub(super) fn apply(tx: &WriteTx<'_>, command: &RequestCommand) -> Result<RequestId, Failed> {
    match command {
        RequestCommand::Create {
            asker,
            kind,
            details,
            on,
        } => create(tx, (*asker, *kind), details, *on),
        RequestCommand::Change {
            request,
            row_version,
            details,
        } => change(tx, (*request, *row_version), details),
        RequestCommand::Act {
            request,
            row_version,
            act,
            on,
        } => take(tx, (*request, *row_version), act, *on),
        RequestCommand::WantBack {
            request,
            row_version,
            day,
        } => want_back(tx, (*request, *row_version), *day),
        RequestCommand::Comment { request, text, on } => comment(tx, *request, text, *on),
    }
}

/// What a step looks at.
pub(super) struct Kept {
    pub(super) id: RequestId,
    direction: Direction,
    kind: RequestKind,
    state: RequestState,
    patron: Option<PatronId>,
    row_version: i64,
}

/// The request, when it is of a branch where the account works (item 27).
fn there(tx: &WriteTx<'_>, request: RequestId) -> Result<Kept, Failed> {
    let found = tx
        .connection()
        .query_row_cached(
            "SELECT direction, kind, state, patron_id, row_version, branch_id
             FROM interlibrary_requests WHERE id = ?1",
            params![request.0],
            |row| {
                let kept = Kept {
                    id: request,
                    direction: direction_at(row, 0)?,
                    kind: kind_at(row, 1)?,
                    state: state_at(row, 2)?,
                    patron: row.get::<_, Option<i64>>(3)?.map(PatronId),
                    row_version: row.get(4)?,
                };
                Ok((kept, BranchId(row.get(5)?)))
            },
        )
        .optional()
        .map_err(storage)?;
    let (kept, branch) = found.ok_or_else(|| refused(RequestRefusal::Unknown))?;
    if kept_to(tx)?.covers(branch) {
        Ok(kept)
    } else {
        Err(refused(RequestRefusal::OtherBranch))
    }
}

/// The same, as the person read it.
fn at(tx: &WriteTx<'_>, (request, version): (RequestId, i64)) -> Result<Kept, Failed> {
    let kept = there(tx, request)?;
    if kept.row_version == version {
        Ok(kept)
    } else {
        Err(refused(RequestRefusal::Stale))
    }
}

/// The details as stored, at a branch that is there and where the account works.
fn taken(
    tx: &WriteTx<'_>,
    kind: RequestKind,
    details: &RequestDetails,
) -> Result<RequestDetails, Failed> {
    let details = details.checked(kind).map_err(refused)?;
    let known = tx
        .connection()
        .query_row_cached(
            "SELECT 1 FROM branches WHERE id = ?1",
            params![details.branch.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?;
    if known.is_none() {
        return Err(refused(RequestRefusal::UnknownBranch));
    }
    if !kept_to(tx)?.covers(details.branch) {
        return Err(refused(RequestRefusal::OtherBranch));
    }
    Ok(details)
}

/// The partner, when it can take a new request (items 9 and 21).
fn partner(connection: &Connection, partner: PartnerId) -> Result<Partner, Failed> {
    let found = super::partners::one(connection, partner)
        .map_err(storage)?
        .ok_or_else(|| refused(RequestRefusal::UnknownPartner))?;
    if found.details.in_use {
        Ok(found)
    } else {
        Err(refused(RequestRefusal::PartnerOutOfUse(found.details.name)))
    }
}

fn create(
    tx: &WriteTx<'_>,
    (asker, kind): (Asker, RequestKind),
    details: &RequestDetails,
    on: Date,
) -> Result<RequestId, Failed> {
    let connection = tx.connection();
    let details = taken(tx, kind, details)?;
    if let Some(day) = details.needed_by.filter(|day| *day < on) {
        return Err(refused(RequestRefusal::PastDay(day)));
    }
    let (patron_id, partner_id) = match asker {
        Asker::Patron(patron) => (Some(known_patron(tx, patron)?), None),
        Asker::Partner(asks) => (None, Some(partner(connection, asks)?.id.0)),
    };
    let direction = asker.direction();
    let work = &details.work;
    connection
        .execute_cached(
            "INSERT INTO interlibrary_requests
                 (direction, kind, state, patron_id, partner_id, branch_id, title, author,
                  publisher, year, edition, number, container, volume, issue, pages, searched,
                  needed_by, note, asked_on)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19, ?20)",
            params![
                direction_name(direction),
                kind_name(kind),
                first_state(direction).as_str(),
                patron_id,
                partner_id,
                details.branch.0,
                work.title,
                work.author,
                work.publisher,
                work.year,
                work.edition,
                work.number,
                work.container,
                work.volume,
                work.issue,
                work.pages,
                work.searched(),
                details.needed_by.map(|day| day.to_string()),
                details.note,
                on.to_string()
            ],
        )
        .map_err(storage)?;
    Ok(RequestId(connection.last_insert_rowid()))
}

/// The number of a patron who is there and whom the account sees.
fn known_patron(tx: &WriteTx<'_>, patron: Option<PatronId>) -> Result<i64, Failed> {
    let unknown = || refused(RequestRefusal::UnknownPatron);
    let patron = patron.ok_or_else(unknown)?;
    let known = tx
        .connection()
        .query_row_cached(
            "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            params![patron.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?;
    if known.is_none() || crate::patron_sight::hides(tx.connection(), tx.actor(), patron)? {
        return Err(unknown());
    }
    Ok(patron.0)
}

fn change(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    details: &RequestDetails,
) -> Result<RequestId, Failed> {
    let kept = at(tx, read)?;
    if !kept.state.is_open() {
        return Err(refused(RequestRefusal::Ended(kept.state)));
    }
    let details = taken(tx, kept.kind, details)?;
    let work = &details.work;
    tx.connection()
        .execute_cached(
            "UPDATE interlibrary_requests
             SET branch_id = ?2, title = ?3, author = ?4, publisher = ?5, year = ?6,
                 edition = ?7, number = ?8, container = ?9, volume = ?10, issue = ?11,
                 pages = ?12, searched = ?13, needed_by = ?14, note = ?15,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                kept.id.0,
                details.branch.0,
                work.title,
                work.author,
                work.publisher,
                work.year,
                work.edition,
                work.number,
                work.container,
                work.volume,
                work.issue,
                work.pages,
                work.searched(),
                details.needed_by.map(|day| day.to_string()),
                details.note
            ],
        )
        .map_err(storage)?;
    Ok(kept.id)
}

/// What was asked for, and at which branch.
fn described(connection: &Connection, request: RequestId) -> Result<(WorkAsked, BranchId), Failed> {
    connection
        .query_row_cached(
            "SELECT title, author, publisher, year, edition, number, branch_id
             FROM interlibrary_requests WHERE id = ?1",
            params![request.0],
            |row| {
                let work = WorkAsked {
                    title: row.get(0)?,
                    author: row.get(1)?,
                    publisher: row.get(2)?,
                    year: row.get(3)?,
                    edition: row.get(4)?,
                    number: row.get(5)?,
                    ..WorkAsked::default()
                };
                Ok((work, BranchId(row.get(6)?)))
            },
        )
        .map_err(storage)
}

/// Whether `step` can be taken with nobody left to receive what was asked for (item 28):
/// the book of the partner still goes back.
const fn alone(step: Step) -> bool {
    matches!(step, Step::Cancel | Step::SendBack)
}

/// The partner wants its book on another day (item 37).
fn want_back(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    day: Option<Date>,
) -> Result<RequestId, Failed> {
    let kept = at(tx, read)?;
    if kept.state != RequestState::Received {
        return Err(refused(RequestRefusal::NoBook));
    }
    super::arrivals::want_back(tx.connection(), kept.id, day)?;
    tx.connection()
        .execute_cached(
            "UPDATE interlibrary_requests SET row_version = row_version + 1 WHERE id = ?1",
            params![kept.id.0],
        )
        .map_err(storage)?;
    Ok(kept.id)
}

/// Takes a step (item 19).
fn take(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    act: &Act,
    on: Date,
) -> Result<RequestId, Failed> {
    let connection = tx.connection();
    let kept = at(tx, read)?;
    let step = act.step();
    let next = after((kept.direction, kept.kind), kept.state, step).ok_or_else(|| {
        refused(RequestRefusal::NotNow {
            step,
            state: kept.state,
        })
    })?;
    if kept.direction == Direction::Ours && kept.patron.is_none() && !alone(step) {
        return Err(refused(RequestRefusal::NoPatron));
    }
    let reason = act
        .reason()
        .map(|reason| RequestField::Reason.said(reason))
        .transpose()
        .map_err(refused)?
        .unwrap_or_default();
    match act {
        Act::Ask { partner, reference } => ask(connection, &kept, (*partner, reference), on)?,
        Act::PartnerAccepts { reference } => {
            refer(connection, kept.id, reference)?;
            answered(connection, kept.id, (true, ""), on)?;
        }
        Act::PartnerRefuses { .. } => {
            answered(connection, kept.id, (false, &reason), on)?;
            // The next one is asked under no number of this one.
            connection
                .execute_cached(
                    "UPDATE interlibrary_requests SET partner_id = NULL, reference = ''
                     WHERE id = ?1",
                    [kept.id.0],
                )
                .map_err(storage)?;
        }
        Act::Deliver if kept.state == RequestState::Sent => {
            answered(connection, kept.id, (true, ""), on)?;
        }
        Act::Receive(arrival) => {
            refer(connection, kept.id, &arrival.reference)?;
            answered(connection, kept.id, (true, ""), on)?;
            let asked = described(connection, kept.id)?;
            super::arrivals::receive(tx, &kept, (&asked.0, asked.1), arrival, on)?;
        }
        Act::SendBack | Act::Cancel { .. } if kept.state == RequestState::Received => {
            super::arrivals::take_off(tx, kept.id)?;
        }
        Act::Approve
        | Act::Refuse { .. }
        | Act::SendBack
        | Act::Deliver
        | Act::Cancel { .. }
        | Act::Reopen => {}
    }
    // What a partner said of one ask is on the ask; the request keeps why it ended.
    let ended = !next.is_open();
    connection
        .execute_cached(
            "UPDATE interlibrary_requests
             SET state = ?2, reason = ?3, finished_on = ?4, row_version = row_version + 1
             WHERE id = ?1",
            params![
                kept.id.0,
                next.as_str(),
                if ended { reason.as_str() } else { "" },
                ended.then(|| on.to_string())
            ],
        )
        .map_err(storage)?;
    Ok(kept.id)
}

/// Asks a partner that supplies this kind, and keeps that it was asked (item 21).
fn ask(
    connection: &Connection,
    kept: &Kept,
    (asked, reference): (PartnerId, &str),
    on: Date,
) -> Result<(), Failed> {
    let found = partner(connection, asked)?;
    let supplies = match kept.kind {
        RequestKind::Loan => found.details.lends_books,
        RequestKind::Copy => found.details.sends_copies,
    };
    if !supplies {
        return Err(refused(RequestRefusal::PartnerDoesNot {
            name: found.details.name,
            kind: kept.kind,
        }));
    }
    connection
        .execute_cached(
            "INSERT INTO interlibrary_asks (request_id, position, partner_id, asked_on)
             SELECT ?1, coalesce(max(position), 0) + 1, ?2, ?3
             FROM interlibrary_asks WHERE request_id = ?1",
            params![kept.id.0, found.id.0, on.to_string()],
        )
        .map_err(storage)?;
    connection
        .execute_cached(
            "UPDATE interlibrary_requests SET partner_id = ?2 WHERE id = ?1",
            params![kept.id.0, found.id.0],
        )
        .map_err(storage)?;
    refer(connection, kept.id, reference)
}

/// Keeps the number the partner gave the request, when it is said.
fn refer(connection: &Connection, request: RequestId, reference: &str) -> Result<(), Failed> {
    let reference = RequestField::Reference
        .checked(reference)
        .map_err(refused)?;
    if !reference.is_empty() {
        connection
            .execute_cached(
                "UPDATE interlibrary_requests SET reference = ?2 WHERE id = ?1",
                params![request.0, reference],
            )
            .map_err(storage)?;
    }
    Ok(())
}

/// Keeps the answer of the partner asked last. One that said yes and then no has said no.
fn answered(
    connection: &Connection,
    request: RequestId,
    (accepted, reason): (bool, &str),
    on: Date,
) -> Result<(), Failed> {
    connection
        .execute_cached(
            "UPDATE interlibrary_asks SET answered_on = ?2, accepted = ?3, reason = ?4
             WHERE request_id = ?1 AND position =
                 (SELECT max(position) FROM interlibrary_asks WHERE request_id = ?1)",
            params![request.0, on.to_string(), accepted, reason],
        )
        .map_err(storage)?;
    Ok(())
}

fn comment(
    tx: &WriteTx<'_>,
    request: RequestId,
    text: &str,
    on: Date,
) -> Result<RequestId, Failed> {
    let kept = there(tx, request)?;
    let text = RequestField::Comment.said(text).map_err(refused)?;
    tx.connection()
        .execute_cached(
            "INSERT INTO interlibrary_comments (request_id, said_on, said_by, text)
             VALUES (?1, ?2, (SELECT id FROM staff_accounts WHERE id = ?3), ?4)",
            params![kept.id.0, on.to_string(), tx.actor(), text],
        )
        .map_err(storage)?;
    Ok(kept.id)
}
