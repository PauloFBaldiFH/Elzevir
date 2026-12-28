// SPDX-License-Identifier: GPL-3.0-or-later
//! What a partner says by its system of what it was asked for, and what it is told
//! (docs/specs/circulation/interlibrary-loan.md, sections 16 and 17).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::interlibrary::partner_answers::{
    Heard, MAX_MESSAGES, MessageId, MessageKept, News, NotKept, NotTaken, PartnerAnswers,
    PartnerSays, Said, WhyNot,
};
use elzevir_app::interlibrary::partner_told::Told;
use elzevir_app::interlibrary::partners::PartnerId;
use elzevir_app::interlibrary::requests::{RequestField, RequestId, RequestRefusal};
use elzevir_app::interlibrary::{InterlibraryCommand, InterlibraryOutput, InterlibraryRefusal};
use elzevir_domain::interlibrary::{RequestState, Step};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::request_reads::{a_day_at, day_at, unknown};
use super::requests::{Failed, Kept, now_is, refused, storage, there};
use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, WriteTx};

const fn not_kept(why: NotKept) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Interlibrary(InterlibraryRefusal::Heard(why)))
}

/// A time a partner was asked by its system.
struct Asked {
    request: RequestId,
    position: i64,
    partner: PartnerId,
    /// Its answer, when it gave one.
    accepted: Option<bool>,
}

/// The time a partner was asked by `number`.
fn asked_by(connection: &Connection, number: &str) -> rusqlite::Result<Option<Asked>> {
    if number.is_empty() {
        return Ok(None);
    }
    connection
        .query_row_cached(
            "SELECT request_id, position, partner_id, answered_on, accepted
             FROM interlibrary_asks WHERE system_number = ?1",
            [number],
            |row| {
                let answered: Option<String> = row.get(3)?;
                Ok(Asked {
                    request: RequestId(row.get(0)?),
                    position: row.get(1)?,
                    partner: PartnerId(row.get(2)?),
                    accepted: match answered {
                        Some(_) => Some(row.get::<_, Option<bool>>(4)?.unwrap_or(false)),
                        None => None,
                    },
                })
            },
        )
        .optional()
}

/// Keeps what a partner said, and takes the step it is, when it still fits (items 125 and
/// 126).
pub(super) fn hear(tx: &WriteTx<'_>, heard: &Heard) -> Result<InterlibraryOutput, Failed> {
    let connection = tx.connection();
    let says = &heard.says;
    let asked = asked_by(connection, &says.number)
        .map_err(storage)?
        .filter(|asked| asked.partner == heard.partner)
        .ok_or_else(|| not_kept(NotKept::Unknown))?;
    room_for(connection, &asked, says)?;
    let on = heard.at.date();
    connection
        .execute_cached(
            "INSERT INTO interlibrary_messages
                 (request_id, partner_id, arrived_on, sent, news, why, note, due_on, expected_on,
                  label, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                asked.request.0,
                asked.partner.0,
                on.to_string(),
                says.sent,
                says.news.as_str(),
                says.why.map(WhyNot::as_str),
                says.note,
                says.due.map(|day| day.to_string()),
                says.expected.map(|day| day.to_string()),
                says.label,
                asked.position
            ],
        )
        .map_err(storage)?;
    refer(connection, &asked, &says.reference)?;
    let kept = there(tx, asked.request)?;
    let step = says.news.step();
    let moved = match step.and_then(|step| Some((step, kept.answered(step)?))) {
        Some((step, next)) => answer(connection, kept, (&asked, step, next), (&heard.reason, on))?,
        None => false,
    };
    Ok(InterlibraryOutput::Heard(
        asked.request,
        step.filter(|_| moved),
    ))
}

/// Refuses a message that arrived before, or of a request that keeps no more.
fn room_for(connection: &Connection, asked: &Asked, says: &PartnerSays) -> Result<(), Failed> {
    let (count, again): (u64, bool) = connection
        .query_row_cached(
            "SELECT count(*),
                    coalesce(max(partner_id = ?2 AND sent = ?3 AND sent <> '' AND news = ?4), 0)
             FROM interlibrary_messages WHERE request_id = ?1",
            params![
                asked.request.0,
                asked.partner.0,
                says.sent,
                says.news.as_str()
            ],
            |row| Ok((super::count_at(row, 0)?, row.get(1)?)),
        )
        .map_err(storage)?;
    if again {
        Err(not_kept(NotKept::Again))
    } else if count >= u64::from(MAX_MESSAGES) {
        Err(not_kept(NotKept::Full))
    } else {
        Ok(())
    }
}

/// Keeps the number the partner gave the request. One longer than a page takes is left out: a
/// part of it would be of another request.
fn refer(connection: &Connection, asked: &Asked, reference: &str) -> Result<(), Failed> {
    let Ok(reference) = RequestField::Reference.checked(reference) else {
        return Ok(());
    };
    if reference.is_empty() {
        return Ok(());
    }
    let write = |sql: &str, key: i64| {
        connection
            .execute_cached(sql, params![asked.request.0, key, reference])
            .map(drop)
            .map_err(storage)
    };
    write(
        "UPDATE interlibrary_asks SET reference = ?3 WHERE request_id = ?1 AND position = ?2",
        asked.position,
    )?;
    write(
        "UPDATE interlibrary_requests SET reference = ?3
         WHERE id = ?1 AND partner_id = ?2 AND finished_on IS NULL",
        asked.partner.0,
    )
}

/// Writes the answer as the staff would, when this partner had not given it (item 125), and
/// says whether it did.
fn answer(
    connection: &Connection,
    kept: Kept,
    (asked, step, next): (&Asked, Step, RequestState),
    (reason, on): (&str, Date),
) -> Result<bool, Failed> {
    let next = match (step, asked.accepted) {
        (Step::PartnerAccepts, None) => {
            super::asks::promised(connection, kept.id, Some(asked.partner), on)?;
            next
        }
        (Step::PartnerRefuses, None | Some(true)) => {
            // One that promised it takes that back only while the request is with it.
            let promise = super::asks::promise(connection, kept.id)?;
            if asked.accepted.is_some()
                && (kept.state != RequestState::Promised
                    || promise != Some((asked.position, asked.partner)))
            {
                return Ok(false);
            }
            super::asks::cannot(connection, &kept, (Some(asked.partner), reason), on)?
        }
        _ => return Ok(false),
    };
    now_is(connection, &(kept, next), "", on)?;
    Ok(true)
}

/// Keeps that `partner` was told `what` of the time it was asked at `position` (item 135). It
/// is as seen: the staff said it.
pub(super) fn told(
    connection: &Connection,
    request: RequestId,
    (position, partner, what): (i64, PartnerId, Told),
    on: Date,
) -> Result<RequestId, Failed> {
    let kept = connection
        .execute_cached(
            "INSERT INTO interlibrary_messages
                 (request_id, position, partner_id, arrived_on, sent, news, note, label, seen)
             SELECT request_id, position, partner_id, ?4, '', ?5, '', '', 1
             FROM interlibrary_asks
             WHERE request_id = ?1 AND position = ?2 AND partner_id = ?3 AND system_number <> ''",
            params![
                request.0,
                position,
                partner.0,
                on.to_string(),
                what.as_str()
            ],
        )
        .map_err(storage)?;
    if kept == 1 {
        Ok(request)
    } else {
        Err(refused(RequestRefusal::NotAsked))
    }
}

/// Says that the messages of `request` up to `last` were seen.
pub(super) fn seen(
    connection: &Connection,
    request: RequestId,
    last: MessageId,
) -> Result<RequestId, Failed> {
    connection
        .execute_cached(
            "UPDATE interlibrary_messages SET seen = 1
             WHERE request_id = ?1 AND id <= ?2 AND seen = 0",
            params![request.0, last.0],
        )
        .map_err(storage)?;
    Ok(request)
}

/// What the partners said of `request` and were told, the last one first.
pub(super) fn of(
    connection: &Connection,
    request: RequestId,
) -> rusqlite::Result<Vec<MessageKept>> {
    connection
        .prepare_cached(
            "SELECT m.id, l.name, m.arrived_on, m.news, m.why, m.note, m.due_on, m.expected_on,
                    m.label, m.seen, m.position
             FROM interlibrary_messages m JOIN partner_libraries l ON l.id = m.partner_id
             WHERE m.request_id = ?1 ORDER BY m.id DESC",
        )?
        .query_map([request.0], message_at)?
        .collect()
}

fn message_at(row: &Row<'_>) -> rusqlite::Result<MessageKept> {
    let news: String = row.get(3)?;
    let why: Option<String> = row.get(4)?;
    Ok(MessageKept {
        id: MessageId(row.get(0)?),
        position: row.get(10)?,
        partner: row.get(1)?,
        on: a_day_at(row, 2)?,
        said: News::named(&news)
            .map(Said::Partner)
            .or_else(|| Told::named(&news).map(Said::Us))
            .ok_or_else(|| unknown(3, &news))?,
        why: why
            .map(|why| WhyNot::named(&why).ok_or_else(|| unknown(4, &why)))
            .transpose()?,
        note: row.get(5)?,
        due: day_at(row, 6)?,
        expected: day_at(row, 7)?,
        label: row.get(8)?,
        seen: row.get(9)?,
    })
}

fn not_taken(error: impl std::fmt::Display) -> NotTaken {
    NotTaken(error.to_string())
}

impl PartnerAnswers for ElzevirStore {
    fn awaits_answers(&self) -> Result<bool, NotTaken> {
        self.readers()
            .read(|connection| {
                connection.query_row_cached(
                    "SELECT EXISTS (SELECT 1 FROM partner_systems)",
                    [],
                    |row| row.get(0),
                )
            })
            .map_err(|error: rusqlite::Error| not_taken(error))
    }

    /// A number nobody was asked by is known by reading alone, so that wrong ones do not make
    /// the desk wait.
    fn take(
        &self,
        says: PartnerSays,
        reason: String,
        at: Zoned,
    ) -> Result<Result<Option<Step>, NotKept>, NotTaken> {
        let asked = self
            .readers()
            .read(|connection| asked_by(connection, &says.number))
            .map_err(|error: rusqlite::Error| not_taken(error))?;
        let Some(asked) = asked else {
            return Ok(Err(NotKept::Unknown));
        };
        let heard = Heard {
            partner: asked.partner,
            says,
            reason,
            at,
        };
        let command = WriteCommand::Interlibrary(InterlibraryCommand::Heard(Box::new(heard)));
        let pending = self.submit(command).map_err(not_taken)?;
        match pending.wait() {
            Ok(WriteOutput::Interlibrary(InterlibraryOutput::Heard(_, step))) => Ok(Ok(step)),
            Ok(_) => Err(not_taken("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Interlibrary(
                InterlibraryRefusal::Heard(why),
            ))) => Ok(Err(why)),
            Err(failure) => Err(not_taken(failure)),
        }
    }
}
