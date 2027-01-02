// SPDX-License-Identifier: GPL-3.0-or-later
//! What is done to a request between libraries, inside the writer's transaction
//! (docs/specs/circulation/interlibrary-loan.md, section 3).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::interlibrary::partners::{Partner, PartnerId};
use elzevir_app::interlibrary::requests::{
    Act, Asker, RequestCommand, RequestDetails, RequestField, RequestId, RequestRefusal, WorkAsked,
};
use elzevir_app::interlibrary::{InterlibraryOutput, InterlibraryRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary::{
    Direction, RequestKind, RequestState, Step, after, first_state,
};
use elzevir_domain::interlibrary_notices::{Reach, RequestNotice};
use elzevir_domain::interlibrary_terms::Accepted;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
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

/// Applies one command.
pub(super) fn apply(
    tx: &WriteTx<'_>,
    command: &RequestCommand,
) -> Result<InterlibraryOutput, Failed> {
    let request = match command {
        RequestCommand::Create {
            asker,
            kind,
            details,
            on,
            past_limit,
            terms,
        } => {
            let who = (*asker, *kind, terms.as_ref());
            create(tx, who, details, (*on, *past_limit))
        }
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
            tell,
        } => {
            let (done, patron) = take(tx, (*request, *row_version), act, *on)?;
            if let (Some(at), Some(patron), Some(notice)) = (tell, patron, told_of(act)) {
                let said = act.reason().unwrap_or_default().trim();
                super::notices::tell_patron(tx.connection(), (done, patron), (notice, said), at)
                    .map_err(storage)?;
            }
            Ok(done)
        }
        RequestCommand::Send {
            request,
            row_version,
            sending,
            at,
        } => {
            let kept = at_step(tx, (*request, *row_version), Step::Send)?;
            let (_, branch) = described(tx.connection(), kept.0.id)?;
            let (item, alerts) = super::sendings::send(tx, (kept.0.id, branch), sending, at)?;
            now_is(tx.connection(), &kept, "", at.date())?;
            return Ok(InterlibraryOutput::Ours(kept.0.id, item, alerts));
        }
        RequestCommand::Lose {
            request,
            row_version,
            reason,
            at,
        } => {
            let kept = at_step(tx, (*request, *row_version), Step::Lose)?;
            let reason = RequestField::Reason.said(reason).map_err(refused)?;
            let item = super::sendings::lose(tx, kept.0.id, at)?;
            now_is(tx.connection(), &kept, &reason, at.date())?;
            return Ok(match item {
                Some(item) => InterlibraryOutput::Ours(kept.0.id, item, Vec::new()),
                None => InterlibraryOutput::Request(kept.0.id),
            });
        }
        RequestCommand::WantBack {
            request,
            row_version,
            day,
        } => want_back(tx, (*request, *row_version), *day),
        RequestCommand::Price {
            request,
            row_version,
            cost,
            paid,
        } => super::costs::price(tx, (*request, *row_version), (*cost, *paid)),
        RequestCommand::Name {
            request,
            row_version,
            name,
        } => super::labels::name(tx, (*request, *row_version), name),
        RequestCommand::Place {
            request,
            row_version,
            batch,
        } => return super::batches::place(tx, (*request, *row_version), *batch),
        RequestCommand::Comment { request, text, on } => {
            comment(tx, *request, (text, false), *on).map(|(kept, _)| kept.id)
        }
        RequestCommand::SeeNews { request, last } => {
            let kept = there(tx, *request)?;
            super::messages::seen(tx.connection(), kept.id, *last)
        }
        RequestCommand::TellPartner {
            request,
            position,
            partner,
            what,
            on,
        } => {
            let kept = there(tx, *request)?;
            super::messages::told(tx.connection(), kept.id, (*position, *partner, *what), *on)
        }
        RequestCommand::Tell { request, text, at } => tell(tx, *request, text, at),
    }?;
    Ok(InterlibraryOutput::Request(request))
}

/// What the patron may be told when `act` is done (item 59).
const fn told_of(act: &Act) -> Option<RequestNotice> {
    match act {
        Act::Receive(_) => Some(RequestNotice::Arrived),
        Act::Refuse { .. } | Act::Cancel { .. } => Some(RequestNotice::Unavailable),
        Act::Approve
        | Act::Ask { .. }
        | Act::PartnerAccepts { .. }
        | Act::PartnerRefuses { .. }
        | Act::SendBack
        | Act::Deliver
        | Act::Reopen => None,
    }
}

/// Writes to the patron, and keeps it among the comments (item 63).
fn tell(tx: &WriteTx<'_>, request: RequestId, text: &str, at: &Zoned) -> Result<RequestId, Failed> {
    let (kept, text) = comment(tx, request, (text, true), at.date())?;
    let patron = kept
        .patron
        .ok_or_else(|| refused(RequestRefusal::NoPatron))?;
    let news = (RequestNotice::News, text.as_str());
    match super::notices::tell_patron(tx.connection(), (kept.id, patron), news, at) {
        Ok(Reach::Reached) => Ok(kept.id),
        Ok(why) => Err(refused(RequestRefusal::NotReached(why))),
        Err(error) => Err(storage(error)),
    }
}

/// What a step looks at.
pub(super) struct Kept {
    pub(super) id: RequestId,
    direction: Direction,
    pub(super) kind: RequestKind,
    pub(super) state: RequestState,
    patron: Option<PatronId>,
    row_version: i64,
}

impl Kept {
    /// Whether it is for a copy from our own shelves, whose steps are those of
    /// [`super::copies`].
    pub(super) const fn is_from_shelf(&self) -> bool {
        matches!(self.direction, Direction::Shelf)
    }

    /// The patron it is for, while they are there.
    pub(super) const fn patron(&self) -> Option<PatronId> {
        self.patron
    }

    /// The state an answer of a partner leads to by `step`; `None` when it does not fit any
    /// more, or there is nobody left to receive what was asked for.
    pub(super) fn answered(&self, step: Step) -> Option<RequestState> {
        self.patron?;
        after((self.direction, self.kind), self.state, step)
    }
}

/// The request, when it is of a branch where the account works (item 27).
pub(super) fn there(tx: &WriteTx<'_>, request: RequestId) -> Result<Kept, Failed> {
    let found = tx
        .connection()
        .query_row_cached(
            "SELECT CASE shelf WHEN 1 THEN 'shelf' ELSE direction END, kind, state, patron_id,
                    row_version, branch_id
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
pub(super) fn at(tx: &WriteTx<'_>, (request, version): (RequestId, i64)) -> Result<Kept, Failed> {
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
pub(super) fn partner(connection: &Connection, partner: PartnerId) -> Result<Partner, Failed> {
    let found = super::partners::one(connection, partner)
        .map_err(storage)?
        .ok_or_else(|| refused(RequestRefusal::UnknownPartner))?;
    if found.details.in_use {
        Ok(found)
    } else {
        Err(refused(RequestRefusal::PartnerOutOfUse(found.details.name)))
    }
}

/// A request that is about to exist.
pub(super) struct New<'a> {
    /// Who asks.
    pub(super) asker: Asker,
    /// What for.
    pub(super) kind: RequestKind,
    /// Where it starts.
    pub(super) state: RequestState,
    /// For one asked on the OPAC, whether it is over a limit (item 51).
    pub(super) portal: Option<bool>,
    /// The terms the patron accepted.
    pub(super) terms: Option<&'a Accepted>,
}

/// A new request made by the staff.
pub(super) fn create(
    tx: &WriteTx<'_>,
    (asker, kind, terms): (Asker, RequestKind, Option<&Accepted>),
    details: &RequestDetails,
    (on, past_limit): (Date, bool),
) -> Result<RequestId, Failed> {
    if let Asker::Patron(Some(patron)) = asker
        && !past_limit
    {
        known_patron(tx, Some(patron))?;
        let over = super::own::reached(tx.connection(), patron, details.branch, on);
        if let Some(limit) = over.map_err(storage)? {
            return Err(refused(RequestRefusal::OverLimit(limit)));
        }
    }
    let new = New {
        asker,
        kind,
        state: first_state(asker.direction()),
        portal: None,
        terms,
    };
    insert(tx, &new, details, on)
}

/// Writes a new request. What its patron says on the OPAC is theirs, and not a note of the
/// staff.
pub(super) fn insert(
    tx: &WriteTx<'_>,
    new: &New<'_>,
    details: &RequestDetails,
    on: Date,
) -> Result<RequestId, Failed> {
    let connection = tx.connection();
    let details = taken(tx, new.kind, details)?;
    if let Some(day) = details.needed_by.filter(|day| *day < on) {
        return Err(refused(RequestRefusal::PastDay(day)));
    }
    let (patron_id, partner_id) = match new.asker {
        Asker::Patron(patron) => (Some(known_patron(tx, patron)?), None),
        Asker::Partner(asks) => (None, Some(partner(connection, asks)?.id.0)),
    };
    let (note, patron_note) = match new.portal {
        None => (details.note.as_str(), ""),
        Some(_) => ("", details.note.as_str()),
    };
    let accepted = match new.asker {
        Asker::Patron(_) => super::costs::accepted(connection, new.kind, new.terms)?,
        Asker::Partner(_) => None,
    };
    let (terms, answer) = accepted.unzip();
    let work = &details.work;
    connection
        .execute_cached(
            "INSERT INTO interlibrary_requests
                 (direction, kind, state, patron_id, partner_id, branch_id, title, author,
                  publisher, year, edition, number, container, volume, issue, pages, searched,
                  needed_by, note, asked_on, patron_note, from_portal, over_limit,
                  terms_id, terms_answer, terms_on)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
            params![
                new.asker.direction().as_str(),
                new.kind.as_str(),
                new.state.as_str(),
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
                note,
                on.to_string(),
                patron_note,
                new.portal.is_some(),
                new.portal.unwrap_or_default(),
                terms,
                answer.unwrap_or_default(),
                terms.map(|_| on.to_string())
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

pub(super) fn change(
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

/// Whose the book is wants it on another day (items 37 and 46).
fn want_back(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    day: Option<Date>,
) -> Result<RequestId, Failed> {
    let kept = at(tx, read)?;
    match kept.state {
        RequestState::Received => super::arrivals::want_back(tx.connection(), kept.id, day)?,
        RequestState::AtPartner => super::sendings::want_back(tx.connection(), kept.id, day)?,
        _ => return Err(refused(RequestRefusal::NoBook)),
    }
    tx.connection()
        .execute_cached(
            "UPDATE interlibrary_requests SET row_version = row_version + 1 WHERE id = ?1",
            params![kept.id.0],
        )
        .map_err(storage)?;
    Ok(kept.id)
}

/// The request as the person read it, and the state `step` leads it to.
pub(super) fn at_step(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    step: Step,
) -> Result<(Kept, RequestState), Failed> {
    let kept = at(tx, read)?;
    let state = kept.state;
    match after((kept.direction, kept.kind), state, step) {
        Some(next) => Ok((kept, next)),
        None => Err(refused(RequestRefusal::NotNow { step, state })),
    }
}

/// Writes the state the step led to, with why it ended when it did. The name the library
/// gave to where it was goes with it (item 97).
pub(super) fn now_is(
    connection: &Connection,
    (kept, next): &(Kept, RequestState),
    reason: &str,
    on: Date,
) -> Result<(), Failed> {
    // What a partner said of one ask is on the ask; the request keeps why it ended.
    let ended = !next.is_open();
    connection
        .execute_cached(
            "UPDATE interlibrary_requests
             SET state = ?2, reason = ?3, finished_on = ?4, over_limit = 0,
                 label = '', public_label = '', row_version = row_version + 1
             WHERE id = ?1",
            params![
                kept.id.0,
                next.as_str(),
                if ended { reason } else { "" },
                ended.then(|| on.to_string())
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// Takes a step (item 19), and says whose the request is.
fn take(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    act: &Act,
    on: Date,
) -> Result<(RequestId, Option<PatronId>), Failed> {
    let connection = tx.connection();
    let step = act.step();
    let (kept, mut next) = at_step(tx, read, step)?;
    if kept.is_from_shelf() {
        let state = kept.state;
        return Err(refused(RequestRefusal::NotNow { step, state }));
    }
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
        Act::Ask {
            partner,
            reference,
            by_mail,
            system_number,
        } => {
            let way = super::asks::Way {
                by_mail: *by_mail,
                system_number,
            };
            super::asks::ask(connection, &kept, (*partner, reference, way), on)?;
        }
        Act::PartnerAccepts { reference, partner } => {
            super::asks::promised(connection, kept.id, *partner, on)?;
            refer(connection, kept.id, reference)?;
        }
        Act::PartnerRefuses { partner, .. } => {
            next = super::asks::cannot(connection, &kept, (*partner, &reason), on)?;
        }
        Act::Deliver if kept.state == RequestState::Sent => {
            super::asks::promised(connection, kept.id, None, on)?;
        }
        Act::Receive(arrival) => {
            if kept.state == RequestState::Sent {
                super::asks::promised(connection, kept.id, None, on)?;
            }
            refer(connection, kept.id, &arrival.reference)?;
            let asked = described(connection, kept.id)?;
            super::arrivals::receive(tx, &kept, (&asked.0, asked.1), arrival, on)?;
        }
        Act::SendBack | Act::Cancel { .. } if kept.state == RequestState::Received => {
            super::arrivals::take_off(tx, kept.id)?;
        }
        // Taken up again, the patron wants it once more.
        Act::Reopen => {
            connection
                .execute_cached(
                    "UPDATE interlibrary_requests SET cancel_asked_on = NULL WHERE id = ?1",
                    [kept.id.0],
                )
                .map_err(storage)?;
        }
        Act::Approve | Act::Refuse { .. } | Act::SendBack | Act::Deliver | Act::Cancel { .. } => {}
    }
    if !next.is_open() {
        super::asks::close(connection, kept.id, on)?;
    }
    let moved = (kept, next);
    now_is(connection, &moved, &reason, on)?;
    Ok((moved.0.id, moved.0.patron))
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

pub(super) fn comment(
    tx: &WriteTx<'_>,
    request: RequestId,
    (text, told): (&str, bool),
    on: Date,
) -> Result<(Kept, String), Failed> {
    let kept = there(tx, request)?;
    let text = RequestField::Comment.said(text).map_err(refused)?;
    tx.connection()
        .execute_cached(
            "INSERT INTO interlibrary_comments (request_id, said_on, said_by, text, told)
             VALUES (?1, ?2, (SELECT id FROM staff_accounts WHERE id = ?3), ?4, ?5)",
            params![kept.id.0, on.to_string(), tx.actor(), text, told],
        )
        .map_err(storage)?;
    Ok((kept, text))
}
