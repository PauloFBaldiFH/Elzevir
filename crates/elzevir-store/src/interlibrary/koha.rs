// SPDX-License-Identifier: GPL-3.0-or-later
//! `koha.bring_interlibrary`: the partner libraries and the requests of Koha
//! (docs/specs/circulation/interlibrary-loan.md, section 10).

use elzevir_app::commands::WriteOutput;
use elzevir_app::interlibrary::partners::{PartnerDetails, PartnerId};
use elzevir_app::interlibrary::requests::{Arrival, RequestId};
use elzevir_app::koha_migration::{
    KohaAsker, KohaInterlibraryBatch, KohaRequest, KohaRequestsMigrated,
};
use elzevir_domain::interlibrary::{Direction, RequestState};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::partners;
use super::requests::{Failed, storage};
use crate::WriteTx;
use crate::cached::CachedStatements;
use crate::koha_circulation::{branch, patron};

/// The name and the code of the partner that stands for one Koha does not name (item 89).
const NOT_NAMED: &str = "Koha";

/// Applies one write.
pub(crate) fn bring(
    tx: &WriteTx<'_>,
    batch: &KohaInterlibraryBatch,
) -> Result<WriteOutput, Failed> {
    let mut done = KohaRequestsMigrated::default();
    match batch {
        KohaInterlibraryBatch::Partners(partners) => {
            for details in partners {
                partners::add(tx.connection(), details)?;
                done.partners += 1;
            }
        }
        KohaInterlibraryBatch::Batches(batches) => {
            for koha in batches {
                if super::batches::bring(tx.connection(), koha)? {
                    done.batches += 1;
                } else {
                    done.batches_without_branch += 1;
                }
            }
        }
        KohaInterlibraryBatch::Requests(requests) => {
            for koha in requests {
                request(tx, koha, &mut done)?;
            }
        }
        KohaInterlibraryBatch::Copies(copies) => {
            for koha in copies {
                match super::koha_copies::bring(tx.connection(), koha)? {
                    Some(added) => done.copies += usize::from(added),
                    None => done.copies_left += 1,
                }
            }
        }
    }
    Ok(WriteOutput::KohaInterlibraryBrought(done))
}

/// The partner with `code`, or the one that stands for those Koha does not name.
fn partner(connection: &Connection, code: Option<&str>) -> Result<PartnerId, Failed> {
    let code = code.unwrap_or(NOT_NAMED);
    let here = connection
        .query_row_cached(
            "SELECT id FROM partner_libraries WHERE code = ?1 COLLATE NOCASE",
            params![code],
            |row| row.get(0).map(PartnerId),
        )
        .optional()
        .map_err(storage)?;
    match here {
        Some(partner) => Ok(partner),
        None => partners::add(
            connection,
            &PartnerDetails {
                name: code.to_owned(),
                code: code.to_owned(),
                ..PartnerDetails::default()
            },
        ),
    }
}

fn request(
    tx: &WriteTx<'_>,
    koha: &KohaRequest,
    done: &mut KohaRequestsMigrated,
) -> Result<(), Failed> {
    let connection = tx.connection();
    let Ok(branch) = branch(connection, &koha.branch)? else {
        done.without_branch += 1;
        return Ok(());
    };
    let mut asked = Vec::new();
    for code in &koha.asked {
        asked.push(partner(connection, code.as_deref())?);
    }
    let (direction, patron_id, partner_id) = match &koha.asker {
        KohaAsker::Patron(who) => {
            let here = who.map(|who| patron(connection, who)).transpose()?;
            let here = here.and_then(Result::ok);
            done.without_patron += usize::from(who.is_some() && here.is_none());
            (Direction::Ours, here, asked.last().copied())
        }
        KohaAsker::Partner(code) => {
            let asks = partner(connection, Some(code))?;
            (Direction::Theirs, None, Some(asks))
        }
    };
    let id = RequestId(koha.number);
    let work = &koha.work;
    connection
        .execute_cached(
            "INSERT INTO interlibrary_requests
                 (id, direction, kind, state, patron_id, partner_id, branch_id, title, author,
                  publisher, year, edition, number, container, volume, issue, pages, searched,
                  note, asked_on, finished_on, reference, over_limit, cancel_asked_on, cost, paid,
                  label, public_label, batch_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28,
                     (SELECT id FROM interlibrary_batches WHERE id = ?29))",
            params![
                id.0,
                direction.as_str(),
                koha.kind.as_str(),
                koha.state.as_str(),
                patron_id,
                partner_id.map(|partner| partner.0),
                branch,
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
                koha.note,
                koha.asked_on.to_string(),
                koha.finished_on.map(|day| day.to_string()),
                koha.reference,
                koha.over_limit,
                koha.cancel_asked.then(|| koha.asked_on.to_string()),
                koha.cost.map(|amount| amount.0),
                koha.paid.map(|amount| amount.0),
                koha.label.name,
                koha.label.public,
                koha.batch
            ],
        )
        .map_err(storage)?;
    asks(connection, (id, koha), &asked).map_err(storage)?;
    comments(connection, (id, koha)).map_err(storage)?;
    if koha.state == RequestState::Received && direction == Direction::Ours {
        done.books += usize::from(book(tx, (id, koha))?);
    }
    done.requests += 1;
    Ok(())
}

/// Each partner asked. Koha keeps no answer: with the book here, or gone back, it was yes of
/// the last one; the others are awaited while the request waits.
fn asks(
    connection: &Connection,
    (id, koha): (RequestId, &KohaRequest),
    partners: &[PartnerId],
) -> rusqlite::Result<()> {
    let waits = koha.state == RequestState::Sent;
    for (position, partner) in partners.iter().enumerate() {
        let sent = matches!(
            koha.state,
            RequestState::Received | RequestState::SentBack | RequestState::Delivered
        ) && position + 1 == partners.len();
        connection.execute_cached(
            "INSERT INTO interlibrary_asks
                 (request_id, position, partner_id, asked_on, answered_on, accepted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id.0,
                i64::try_from(position + 1).unwrap_or(i64::MAX),
                partner.0,
                koha.asked_on.to_string(),
                (!waits).then(|| koha.asked_on.to_string()),
                (!waits).then_some(sent)
            ],
        )?;
    }
    Ok(())
}

fn comments(
    connection: &Connection,
    (id, koha): (RequestId, &KohaRequest),
) -> rusqlite::Result<()> {
    for comment in &koha.comments {
        connection.execute_cached(
            "INSERT INTO interlibrary_comments (request_id, said_on, said_by, text)
             VALUES (?1, ?2, (SELECT id FROM staff_accounts WHERE login = ?3), ?4)",
            params![id.0, comment.on.to_string(), comment.by, comment.text],
        )?;
    }
    Ok(())
}

/// Says that the Item Koha made for the request is of the partner (item 90). Only the
/// barcode Koha gives such an Item tells it from one of ours, and only alone in its record.
///
/// Koha: `Koha::ILL::Request::check_out`.
fn book(tx: &WriteTx<'_>, (id, koha): (RequestId, &KohaRequest)) -> Result<bool, Failed> {
    let connection = tx.connection();
    let barcode = Arrival::proposed_barcode(id);
    let found: Option<(i64, i64)> = connection
        .query_row_cached(
            "SELECT id, instance_id FROM items t WHERE barcode = ?1
             AND NOT EXISTS (SELECT 1 FROM items o
                             WHERE o.instance_id = t.instance_id AND o.id <> t.id)",
            params![barcode],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let Some((item, instance)) = found else {
        return Ok(false);
    };
    connection
        .execute_cached(
            "INSERT INTO interlibrary_arrivals
                 (request_id, item_id, instance_id, barcode, received_on, wanted_back)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id.0,
                item,
                instance,
                barcode,
                koha.asked_on.to_string(),
                koha.wanted_back.map(|day| day.to_string())
            ],
        )
        .map_err(storage)?;
    // As for one received here, the public does not see its record.
    connection
        .execute_cached(
            "UPDATE instances SET opac_hidden = 1 WHERE id = ?1",
            params![instance],
        )
        .map_err(storage)?;
    crate::catalog::reindex(tx, elzevir_domain::catalog::InstanceId(instance))?;
    Ok(true)
}
