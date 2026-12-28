// SPDX-License-Identifier: GPL-3.0-or-later
//! The partners that were asked for what a request wants, one or several at once
//! (docs/specs/circulation/interlibrary-loan.md, items 21 and 67 to 72).

use elzevir_app::interlibrary::partner_mail::PartnerMail;
use elzevir_app::interlibrary::partners::PartnerId;
use elzevir_app::interlibrary::requests::{Request, RequestField, RequestId, RequestRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary::RequestState;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::requests::{Failed, Kept, partner, refused, storage};
use crate::StoreError;
use crate::cached::CachedStatements;

/// A partner that has not answered: its place among those asked, which one it is, and the
/// number it gave.
struct Waiting {
    position: i64,
    partner: PartnerId,
    reference: String,
}

/// How a partner was asked, when not by hand.
pub(super) struct Way<'a> {
    /// By a message to its e-mail address.
    pub(super) by_mail: bool,
    /// By its system, with this number; empty when not.
    pub(super) system_number: &'a str,
}

/// Those that have not answered, the first one asked first.
fn waiting(connection: &Connection, request: RequestId) -> Result<Vec<Waiting>, Failed> {
    let read = || -> rusqlite::Result<Vec<Waiting>> {
        connection
            .prepare_cached(
                "SELECT position, partner_id, reference FROM interlibrary_asks
                 WHERE request_id = ?1 AND answered_on IS NULL ORDER BY position",
            )?
            .query_map([request.0], |row| {
                Ok(Waiting {
                    position: row.get(0)?,
                    partner: PartnerId(row.get(1)?),
                    reference: row.get(2)?,
                })
            })?
            .collect()
    };
    read().map_err(storage)
}

/// Asks a partner that supplies this kind and owes no answer, and keeps that it was asked
/// (items 21 and 72).
pub(super) fn ask(
    connection: &Connection,
    kept: &Kept,
    (asked, reference, way): (PartnerId, &str, Way<'_>),
    on: Date,
) -> Result<(), Failed> {
    let found = partner(connection, asked)?;
    if !found.supplies(kept.kind) {
        return Err(refused(RequestRefusal::PartnerDoesNot {
            name: found.details.name,
            kind: kept.kind,
        }));
    }
    if waiting(connection, kept.id)?
        .iter()
        .any(|one| one.partner == found.id)
    {
        return Err(refused(RequestRefusal::StillWaits(found.details.name)));
    }
    let reference = RequestField::Reference
        .checked(reference)
        .map_err(refused)?;
    let mailed_to = if way.by_mail {
        found.details.email
    } else {
        String::new()
    };
    connection
        .execute_cached(
            "INSERT INTO interlibrary_asks
                 (request_id, position, partner_id, asked_on, reference, mailed_to, system_number)
             SELECT ?1, coalesce(max(position), 0) + 1, ?2, ?3, ?4, ?5, ?6
             FROM interlibrary_asks WHERE request_id = ?1",
            params![
                kept.id.0,
                found.id.0,
                on.to_string(),
                reference,
                mailed_to,
                way.system_number
            ],
        )
        .map_err(storage)?;
    is_of(connection, kept.id, Some((found.id, &reference)))
}

/// Says which partner the request is with, and the number it has there.
fn is_of(
    connection: &Connection,
    request: RequestId,
    with: Option<(PartnerId, &str)>,
) -> Result<(), Failed> {
    connection
        .execute_cached(
            "UPDATE interlibrary_requests SET partner_id = ?2, reference = ?3 WHERE id = ?1",
            params![
                request.0,
                with.map(|(partner, _)| partner.0),
                with.map_or("", |(_, reference)| reference)
            ],
        )
        .map(drop)
        .map_err(storage)
}

/// Keeps the answer of the partner asked at `position`.
fn answered(
    connection: &Connection,
    (request, position): (RequestId, i64),
    (accepted, reason): (bool, &str),
    on: Date,
) -> Result<(), Failed> {
    connection
        .execute_cached(
            "UPDATE interlibrary_asks SET answered_on = ?3, accepted = ?4, reason = ?5
             WHERE request_id = ?1 AND position = ?2",
            params![request.0, position, on.to_string(), accepted, reason],
        )
        .map(drop)
        .map_err(storage)
}

/// The one of `waiting` that `said` names; with nobody named, the only one.
fn which(waiting: Vec<Waiting>, said: Option<PartnerId>) -> Result<Waiting, Failed> {
    let Some(said) = said else {
        let mut waiting = waiting.into_iter();
        return match (waiting.next(), waiting.next()) {
            (Some(only), None) => Ok(only),
            (Some(_), Some(_)) => Err(refused(RequestRefusal::WhichPartner)),
            (None, _) => Err(refused(RequestRefusal::NotAsked)),
        };
    };
    waiting
        .into_iter()
        .find(|one| one.partner == said)
        .ok_or_else(|| refused(RequestRefusal::NotAsked))
}

/// One of the partners asked will send it: the request is with it from now on.
pub(super) fn promised(
    connection: &Connection,
    request: RequestId,
    said: Option<PartnerId>,
    on: Date,
) -> Result<(), Failed> {
    let one = which(waiting(connection, request)?, said)?;
    answered(connection, (request, one.position), (true, ""), on)?;
    is_of(connection, request, Some((one.partner, &one.reference)))
}

/// Which ask the request was promised by, and the partner it is with.
pub(super) fn promise(
    connection: &Connection,
    request: RequestId,
) -> Result<Option<(i64, PartnerId)>, Failed> {
    connection
        .query_row_cached(
            "SELECT a.position, a.partner_id FROM interlibrary_asks a
             JOIN interlibrary_requests r
               ON r.id = a.request_id AND r.partner_id = a.partner_id
             WHERE a.request_id = ?1 AND a.accepted = 1 ORDER BY a.position DESC LIMIT 1",
            [request.0],
            |row| Ok((row.get(0)?, PartnerId(row.get(1)?))),
        )
        .optional()
        .map_err(storage)
}

/// One of the partners cannot, or can no longer. The request stays with the one that promised
/// it, waits for the others that were asked, or goes back to be asked (item 72).
pub(super) fn cannot(
    connection: &Connection,
    kept: &Kept,
    (said, reason): (Option<PartnerId>, &str),
    on: Date,
) -> Result<RequestState, Failed> {
    let mut asked = waiting(connection, kept.id)?;
    if kept.state == RequestState::Promised
        && let Some((position, partner)) = promise(connection, kept.id)?
    {
        if said.is_some_and(|said| said != partner) {
            let one = which(asked, said)?;
            answered(connection, (kept.id, one.position), (false, reason), on)?;
            return Ok(RequestState::Promised);
        }
        answered(connection, (kept.id, position), (false, reason), on)?;
        return left(connection, kept.id, asked.last());
    }
    let one = which(asked, said)?;
    answered(connection, (kept.id, one.position), (false, reason), on)?;
    asked = waiting(connection, kept.id)?;
    left(connection, kept.id, asked.last())
}

/// The request ended, and no answer is awaited any more: taken up again, every partner may be
/// asked anew. One that cannot always says why, so no reason is no answer.
pub(super) fn close(connection: &Connection, request: RequestId, on: Date) -> Result<(), Failed> {
    connection
        .execute_cached(
            "UPDATE interlibrary_asks SET answered_on = ?2, accepted = 0
             WHERE request_id = ?1 AND answered_on IS NULL",
            params![request.0, on.to_string()],
        )
        .map(drop)
        .map_err(storage)
}

/// Where the request is once a partner is crossed off: with the one asked `last` of those
/// that still wait, or to be asked again, under no number of the one that cannot.
fn left(
    connection: &Connection,
    request: RequestId,
    last: Option<&Waiting>,
) -> Result<RequestState, Failed> {
    is_of(
        connection,
        request,
        last.map(|one| (one.partner, one.reference.as_str())),
    )?;
    Ok(match last {
        Some(_) => RequestState::Sent,
        None => RequestState::Approved,
    })
}

/// What the message to the partners is written from (items 67, 70 and 71).
pub(super) fn mail(connection: &Connection, request: Request) -> Result<PartnerMail, StoreError> {
    let branch = request.details.branch;
    let contact = crate::registries::contacts(connection)?
        .into_iter()
        .find(|(of, _)| *of == branch)
        .map(|(_, contact)| contact)
        .unwrap_or_default();
    let mut partners = super::partners::all(connection)?;
    partners.sort_by_cached_key(|one| {
        let name = elzevir_app::authority_duplicates::folded(&one.details.name);
        (name, one.id)
    });
    Ok(PartnerMail {
        suppliers: PartnerMail::suppliers(&request, partners),
        contact,
        text: text(connection, branch)?,
        reply_to: super::notices::answers_to(connection, branch)?,
        request,
    })
}

/// The text of `branch` in the language of the library, or that of the library.
fn text(connection: &Connection, branch: BranchId) -> rusqlite::Result<Option<NoticeText>> {
    connection
        .query_row_cached(
            "SELECT subject, body FROM
                 (SELECT 0 AS place, subject, body FROM branch_notice_texts
                  WHERE branch_id = ?1 AND kind = ?2 AND language = ''
                  UNION ALL SELECT 1, subject, body FROM notice_texts WHERE kind = ?2)
             ORDER BY place LIMIT 1",
            params![branch.0, NoticeTextKind::PartnerRequest.as_str()],
            |row| {
                Ok(NoticeText {
                    subject: row.get(0)?,
                    body: row.get(1)?,
                })
            },
        )
        .optional()
}
