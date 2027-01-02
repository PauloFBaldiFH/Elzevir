// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages read of the requests between libraries
//! (docs/specs/circulation/interlibrary-loan.md, items 25 to 28).

use elzevir_app::authority_duplicates::folded;
use elzevir_app::catalog::LoanedUntil;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::interlibrary::batches::BatchId;
use elzevir_app::interlibrary::partner_mail::PartnerMail;
use elzevir_app::interlibrary::partners::{Partner, PartnerId};
use elzevir_app::interlibrary::requests::{
    AskMade, AskerSeen, CommentMade, Next, PartnerBook, Place, Portal, Queue, QueueQuery,
    REQUESTS_PAGE_SIZE, Request, RequestCommand, RequestDetails, RequestError, RequestId,
    RequestRow, Requests, WorkAsked,
};
use elzevir_app::interlibrary::{InterlibraryCommand, InterlibraryOutput, InterlibraryRefusal};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, InstanceId, Money, PolicyId};
use elzevir_domain::checkout::Alert;
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState};
use elzevir_domain::interlibrary_labels::Label;
use elzevir_domain::interlibrary_notices::Reach;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, ToSql, params};

use crate::items_apart::kept_to_actor;
use crate::patron_sight::{branches, sight};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError};

/// A stored text the code does not know.
pub(super) fn unknown(column: usize, text: &str) -> rusqlite::Error {
    let said = format!("{text:?} is not known here");
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, said.into())
}

pub(super) fn state_at(row: &Row<'_>, column: usize) -> rusqlite::Result<RequestState> {
    let name: String = row.get(column)?;
    RequestState::from_name(&name).ok_or_else(|| unknown(column, &name))
}

pub(super) fn direction_at(row: &Row<'_>, column: usize) -> rusqlite::Result<Direction> {
    let name: String = row.get(column)?;
    Direction::from_name(&name).ok_or_else(|| unknown(column, &name))
}

pub(super) fn kind_at(row: &Row<'_>, column: usize) -> rusqlite::Result<RequestKind> {
    match row.get::<_, String>(column)?.as_str() {
        "loan" => Ok(RequestKind::Loan),
        "copy" => Ok(RequestKind::Copy),
        other => Err(unknown(column, other)),
    }
}

pub(super) fn day_at(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Date>> {
    row.get::<_, Option<String>>(column)?
        .map(|day| {
            day.parse().map_err(|error: jiff::Error| {
                rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
            })
        })
        .transpose()
}

pub(super) fn a_day_at(row: &Row<'_>, column: usize) -> rusqlite::Result<Date> {
    day_at(row, column)?.ok_or_else(|| unknown(column, ""))
}

/// Where the book of a partner is, by its loans (item 34); `r` is the request. With nobody
/// left to take it, it goes back.
macro_rules! place {
    () => {
        "(SELECT CASE
             WHEN EXISTS (SELECT 1 FROM loans o WHERE o.item_id = a.item_id) THEN 'lent'
             WHEN r.patron_id IS NULL
                  OR EXISTS (SELECT 1 FROM returned_loans o WHERE o.item_id = a.item_id)
                 THEN 'back'
             ELSE 'waits' END
         FROM interlibrary_arrivals a WHERE a.request_id = r.id AND a.item_id IS NOT NULL)"
    };
}
pub(super) use place;

pub(super) fn place_at(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Place>> {
    Ok(match row.get::<_, Option<String>>(column)?.as_deref() {
        None => None,
        Some("waits") => Some(Place::Waits),
        Some("lent") => Some(Place::Lent),
        Some("back") => Some(Place::Back),
        Some(other) => return Err(unknown(column, other)),
    })
}

/// The place of [`Next`] a request waits at, as [`Next::of`] says; a test compares the two.
const NEXT: &str = concat!(
    "CASE
        WHEN r.state = 'asked' THEN 0
        WHEN r.state = 'approved' AND r.direction = 'ours' THEN 1
        WHEN r.state = 'sent' THEN 2
        WHEN r.state = 'promised' THEN 3
        WHEN r.state = 'received' THEN CASE ",
    place!(),
    "
            WHEN 'waits' THEN 4 WHEN 'lent' THEN 5 ELSE 6 END
        WHEN r.state = 'approved' THEN 7
        WHEN r.state = 'at_partner' THEN 8
        ELSE 9 END"
);

/// Those of the words (`?1`, a JSON list), number (`?2`), card or the library's own name for
/// where it is (`?3`), branch (`?4`) and
/// branches of the account (`?5`) and batch (`?7`) asked for. The card finds only who the account sees
/// (`?6`). With `?8`, those alone with news of a partner nobody saw. The copies from our own
/// shelves have a queue of their own.
const FILTERED: &str = "r.shelf = 0 AND (NOT EXISTS (SELECT 1 FROM json_each(?1) w
                         WHERE instr(r.searched, w.value) = 0)
         OR r.id = ?2
         OR r.label = ?3 COLLATE NOCASE
         OR r.patron_id = (SELECT p.id FROM patrons p
             WHERE p.cardnumber = ?3 AND p.anonymized_at IS NULL
               AND (?6 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?6)))))
     AND (?4 IS NULL OR r.branch_id = ?4)
     AND (?5 IS NULL OR r.branch_id IN (SELECT value FROM json_each(?5)))
     AND (?7 IS NULL OR r.batch_id = ?7)
     AND (NOT ?8 OR EXISTS (SELECT 1 FROM interlibrary_messages m
                            WHERE m.request_id = r.id AND m.seen = 0))";

/// What [`row_at`] reads. `?6` is the branches whose patrons the account sees.
const ROW: &str = concat!(
    "SELECT r.id, r.kind, r.direction, r.state, r.title, r.author, r.patron_id,
            coalesce(p.preferred_name, p.first_name), p.surname, p.cardnumber,
            ?6 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?6)),
            r.partner_id, l.name, b.name, r.asked_on, r.needed_by,
            CASE WHEN r.state = 'received' THEN ",
    place!(),
    " END, s.due, r.from_portal, r.over_limit, r.cancel_asked_on,
            r.label, r.public_label, g.id, g.name,
            EXISTS (SELECT 1 FROM interlibrary_messages m WHERE m.request_id = r.id AND m.seen = 0)
     FROM interlibrary_requests r
     JOIN branches b ON b.id = r.branch_id
     LEFT JOIN patrons p ON p.id = r.patron_id
     LEFT JOIN partner_libraries l ON l.id = r.partner_id
     LEFT JOIN interlibrary_batches g ON g.id = r.batch_id
     LEFT JOIN interlibrary_sendings s ON s.request_id = r.id AND s.ended_at IS NULL"
);

fn row_at(row: &Row<'_>) -> rusqlite::Result<RequestRow> {
    let direction = direction_at(row, 2)?;
    let partner: Option<(i64, String)> = row.get::<_, Option<i64>>(11)?.zip(row.get(12)?);
    let (asker, supplier) = match (direction, partner) {
        (Direction::Theirs, Some((id, name))) => {
            let id = PartnerId(id);
            (AskerSeen::Partner { id, name }, None)
        }
        (_, supplier) => (patron_at(row)?, supplier.map(|(_, name)| name)),
    };
    Ok(RequestRow {
        id: RequestId(row.get(0)?),
        kind: kind_at(row, 1)?,
        direction,
        state: state_at(row, 3)?,
        title: row.get(4)?,
        author: row.get(5)?,
        asker,
        partner: supplier,
        branch: row.get(13)?,
        asked_on: a_day_at(row, 14)?,
        needed_by: day_at(row, 15)?,
        place: place_at(row, 16)?,
        // A day that cannot be read tells no delay.
        due: crate::catalog::loaned_until(row, 17)?.and_then(LoanedUntil::day),
        portal: Portal {
            asked: row.get(18)?,
            over_limit: row.get(19)?,
            given_up_on: day_at(row, 20)?,
        },
        label: Label {
            name: row.get(21)?,
            public: row.get(22)?,
        },
        batch: row
            .get::<_, Option<i64>>(23)?
            .map(BatchId)
            .zip(row.get(24)?),
        news: row.get(25)?,
    })
}

/// Who asked, by what the account may see (item 27): the columns 6 to 10 of [`ROW`].
pub(super) fn patron_at(row: &Row<'_>) -> rusqlite::Result<AskerSeen> {
    let Some(id) = row.get::<_, Option<i64>>(6)? else {
        return Ok(AskerSeen::Forgotten);
    };
    if !row.get::<_, Option<bool>>(10)?.unwrap_or(false) {
        return Ok(AskerSeen::Elsewhere);
    }
    let first: Option<String> = row.get(7)?;
    let surname: String = row.get(8)?;
    let name = [first.unwrap_or_default(), surname].join(" ");
    Ok(AskerSeen::Patron {
        id: PatronId(id),
        name: name.trim().to_owned(),
        card: row.get(9)?,
    })
}

/// What [`FILTERED`] and [`ROW`] are asked with, from `?1` to `?8`.
struct Filters {
    words: String,
    number: Option<i64>,
    card: Option<String>,
    branch: Option<i64>,
    kept: Option<String>,
    seen: Option<String>,
    batch: Option<i64>,
    news: bool,
}

impl Filters {
    fn of(connection: &Connection, query: &QueueQuery) -> Result<Self, StoreError> {
        let actor = query.asked_by.0;
        let asked = query.words.trim();
        let words: Vec<String> = folded(asked)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        Ok(Self {
            words: serde_json::Value::from(words).to_string(),
            number: asked.parse().ok(),
            card: (!asked.is_empty()).then(|| asked.to_owned()),
            branch: query.branch.map(|branch| branch.0),
            kept: branches(&kept_to_actor(connection, actor)?),
            seen: branches(&sight(connection, actor)?),
            batch: query.batch.map(|batch| batch.0),
            news: query.news,
        })
    }

    fn values(&self) -> [&dyn ToSql; 8] {
        [
            &self.words,
            &self.number,
            &self.card,
            &self.branch,
            &self.kept,
            &self.seen,
            &self.batch,
            &self.news,
        ]
    }
}

/// How many requests `query` asks for wait for each thing, in the order of [`Next::ALL`].
pub(super) fn counts(
    connection: &Connection,
    query: &QueueQuery,
) -> Result<[u64; Next::ALL.len()], StoreError> {
    counted(connection, &Filters::of(connection, query)?)
}

fn counted(
    connection: &Connection,
    filters: &Filters,
) -> Result<[u64; Next::ALL.len()], StoreError> {
    // `FILTERED`, `NEXT` and `ROW` are constants of this module, never external text.
    let mut counts = [0_u64; Next::ALL.len()];
    let mut counted = connection.prepare_cached(&format!(
        "SELECT {NEXT}, count(*) FROM interlibrary_requests r WHERE {FILTERED} GROUP BY 1"
    ))?;
    for found in counted.query_map(&filters.values()[..], |row| {
        Ok((row.get::<_, i64>(0)?, super::count_at(row, 1)?))
    })? {
        let (place, count) = found?;
        if let Some(slot) = usize::try_from(place)
            .ok()
            .and_then(|at| counts.get_mut(at))
        {
            *slot = count;
        }
    }
    Ok(counts)
}

fn queue(connection: &Connection, query: &QueueQuery) -> Result<Queue, StoreError> {
    let filters = Filters::of(connection, query)?;
    let counts = counted(connection, &filters)?;
    let place = query
        .next
        .and_then(|next| (0_i64..).zip(Next::ALL).find(|(_, of)| *of == next))
        .map(|(place, _)| place);
    let page = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
    let (size, offset) = (page(REQUESTS_PAGE_SIZE), page(query.offset));
    let mut statement = connection.prepare_cached(&format!(
        "{ROW} WHERE {FILTERED} AND CASE WHEN ?9 IS NULL THEN {NEXT} < 9 ELSE {NEXT} = ?9 END
         ORDER BY r.finished_on DESC, coalesce(s.due, r.needed_by) IS NULL,
                  coalesce(substr(s.due, 1, 10), r.needed_by), r.asked_on, r.id
         LIMIT ?10 OFFSET ?11"
    ))?;
    let mut asked = filters.values().to_vec();
    asked.extend([&place as &dyn ToSql, &size, &offset]);
    let rows = statement
        .query_map(&asked[..], row_at)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Queue { counts, rows })
}

fn one(
    connection: &Connection,
    actor: StaffId,
    request: RequestId,
) -> Result<Option<Request>, StoreError> {
    let kept = kept_to_actor(connection, actor.0)?;
    let seen = branches(&sight(connection, actor.0)?);
    let none = rusqlite::types::Null;
    let row = connection
        .prepare_cached(&format!("{ROW} WHERE r.id = ?1 AND r.shelf = 0"))?
        .query_row(params![request.0, none, none, none, none, seen], row_at)
        .optional()?;
    let Some(row) = row else {
        return Ok(None);
    };
    let read = connection
        .prepare_cached(
            "SELECT title, author, publisher, year, edition, number, container, volume, issue,
                    pages, branch_id, needed_by, note, reference, reason, finished_on,
                    row_version, patron_note, cost, paid
             FROM interlibrary_requests WHERE id = ?1",
        )?
        .query_row([request.0], |found| {
            Ok(Request {
                row,
                details: RequestDetails {
                    work: WorkAsked {
                        title: found.get(0)?,
                        author: found.get(1)?,
                        publisher: found.get(2)?,
                        year: found.get(3)?,
                        edition: found.get(4)?,
                        number: found.get(5)?,
                        container: found.get(6)?,
                        volume: found.get(7)?,
                        issue: found.get(8)?,
                        pages: found.get(9)?,
                    },
                    branch: BranchId(found.get(10)?),
                    needed_by: day_at(found, 11)?,
                    note: found.get(12)?,
                },
                patron_note: found.get(17)?,
                reference: found.get(13)?,
                reason: found.get(14)?,
                finished_on: day_at(found, 15)?,
                arrived: None,
                sent: None,
                asks: Vec::new(),
                messages: Vec::new(),
                comments: Vec::new(),
                terms: None,
                cost: found.get::<_, Option<i64>>(18)?.map(Money),
                paid: found.get::<_, Option<i64>>(19)?.map(Money),
                charges: Vec::new(),
                names: Vec::new(),
                batches: Vec::new(),
                reach: None,
                row_version: found.get(16)?,
            })
        })?;
    if !kept.covers(read.details.branch) {
        return Ok(None);
    }
    Ok(Some(Request {
        arrived: super::arrivals::arrived(connection, request)?,
        sent: super::sendings::sent(connection, request)?,
        asks: asks(connection, request)?,
        messages: super::messages::of(connection, request)?,
        comments: comments(connection, request)?,
        terms: super::costs::terms(connection, request)?,
        // What was charged is of the account of a patron: for who sees them (item 83).
        charges: if matches!(read.row.asker, AskerSeen::Patron { .. }) {
            super::costs::charges(connection, request)?
        } else {
            Vec::new()
        },
        names: super::labels::names(connection)?,
        batches: super::batches::choices(connection, actor)?,
        reach: reach(connection, request)?,
        ..read
    }))
}

/// Whether the patron who asked can be told (item 61).
pub(super) fn reach(
    connection: &Connection,
    request: RequestId,
) -> rusqlite::Result<Option<Reach>> {
    let patron: Option<i64> = connection
        .prepare_cached("SELECT patron_id FROM interlibrary_requests WHERE id = ?1")?
        .query_row([request.0], |row| row.get(0))?;
    patron
        .map(|patron| super::notices::reach(connection, PatronId(patron)))
        .transpose()
}

fn asks(connection: &Connection, request: RequestId) -> rusqlite::Result<Vec<AskMade>> {
    connection
        .prepare_cached(
            "SELECT l.name, a.asked_on, a.answered_on, a.accepted, a.reason, l.id, a.reference,
                    a.mailed_to, a.system_number, a.position
             FROM interlibrary_asks a JOIN partner_libraries l ON l.id = a.partner_id
             WHERE a.request_id = ?1 ORDER BY a.position",
        )?
        .query_map([request.0], |row| {
            Ok(AskMade {
                position: row.get(9)?,
                id: PartnerId(row.get(5)?),
                reference: row.get(6)?,
                mailed_to: row.get(7)?,
                system_number: row.get(8)?,
                partner: row.get(0)?,
                asked_on: a_day_at(row, 1)?,
                answer: day_at(row, 2)?.zip(row.get(3)?),
                reason: row.get(4)?,
            })
        })?
        .collect()
}

pub(super) fn comments(
    connection: &Connection,
    request: RequestId,
) -> rusqlite::Result<Vec<CommentMade>> {
    connection
        .prepare_cached(
            "SELECT c.said_on, a.login, c.text, c.told
             FROM interlibrary_comments c LEFT JOIN staff_accounts a ON a.id = c.said_by
             WHERE c.request_id = ?1 ORDER BY c.id",
        )?
        .query_map([request.0], |row| {
            Ok(CommentMade {
                on: a_day_at(row, 0)?,
                by: row.get(1)?,
                text: row.get(2)?,
                told: row.get(3)?,
            })
        })?
        .collect()
}

pub(super) fn patron_of_card(
    connection: &Connection,
    actor: StaffId,
    card: &str,
) -> Result<Option<PatronId>, StoreError> {
    let patron = connection
        .prepare_cached("SELECT id FROM patrons WHERE cardnumber = ?1 AND anonymized_at IS NULL")?
        .query_row([card], |row| row.get(0).map(PatronId))
        .optional()?;
    Ok(match patron {
        Some(patron) if crate::patron_sight::hides(connection, Some(actor.0), patron)? => None,
        found => found,
    })
}

fn policies(connection: &Connection) -> Result<Vec<(PolicyId, String)>, StoreError> {
    let mut found: Vec<(PolicyId, String)> = connection
        .prepare_cached("SELECT id, name FROM circulation_policies")?
        .query_map([], |row| Ok((PolicyId(row.get(0)?), row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    found.sort_by_cached_key(|(id, name)| (folded(name), id.0));
    Ok(found)
}

fn proposed(
    connection: &Connection,
    request: RequestId,
) -> Result<(Option<u16>, Option<PolicyId>), StoreError> {
    let days = connection
        .prepare_cached(
            "SELECT CASE r.direction WHEN 'ours' THEN l.loan_days ELSE l.borrow_days END
             FROM interlibrary_requests r
             JOIN partner_libraries l ON l.id = r.partner_id WHERE r.id = ?1",
        )?
        .query_row([request.0], |row| row.get(0))
        .optional()?
        .flatten();
    let policy = connection
        .prepare_cached(
            "SELECT t.policy_id FROM interlibrary_arrivals a JOIN items t ON t.id = a.item_id
             ORDER BY a.request_id DESC LIMIT 1",
        )?
        .query_row([], |row| row.get(0).map(PolicyId))
        .optional()?;
    Ok((days, policy))
}

/// Those of `partners` in use that supply `kind`, by name.
fn in_use_for(partners: Vec<Partner>, kind: Option<RequestKind>) -> Vec<(PartnerId, String)> {
    let mut named: Vec<_> = partners
        .into_iter()
        .filter(|one| one.details.in_use && kind.is_none_or(|kind| one.supplies(kind)))
        .map(|one| (one.id, one.details.name))
        .collect();
    named.sort_by_cached_key(|(id, name)| (folded(name), *id));
    named
}

fn unavailable(error: impl std::fmt::Display) -> RequestError {
    RequestError::Unavailable(error.to_string())
}

impl Requests for ElzevirStore {
    fn queue(&self, query: &QueueQuery) -> Result<Queue, RequestError> {
        self.readers()
            .read(|connection| queue(connection, query))
            .map_err(unavailable)
    }

    fn request(&self, actor: StaffId, request: RequestId) -> Result<Option<Request>, RequestError> {
        self.readers()
            .read(|connection| one(connection, actor, request))
            .map_err(unavailable)
    }

    fn patron_of_card(&self, actor: StaffId, card: &str) -> Result<Option<PatronId>, RequestError> {
        self.readers()
            .read(|connection| patron_of_card(connection, actor, card))
            .map_err(unavailable)
    }

    fn lender(&self, instance: InstanceId) -> Result<Option<PartnerBook>, RequestError> {
        self.readers()
            .read(|connection| {
                super::arrivals::lender(connection, instance).map_err(StoreError::from)
            })
            .map_err(unavailable)
    }

    fn policies(&self) -> Result<Vec<(PolicyId, String)>, RequestError> {
        self.readers().read(policies).map_err(unavailable)
    }

    fn proposed(
        &self,
        request: RequestId,
    ) -> Result<(Option<u16>, Option<PolicyId>), RequestError> {
        self.readers()
            .read(|connection| proposed(connection, request))
            .map_err(unavailable)
    }

    fn partners_for(
        &self,
        kind: Option<RequestKind>,
    ) -> Result<Vec<(PartnerId, String)>, RequestError> {
        self.readers()
            .read(super::partners::all)
            .map(|partners| in_use_for(partners, kind))
            .map_err(unavailable)
    }

    fn partner_mail(
        &self,
        actor: StaffId,
        request: RequestId,
    ) -> Result<Option<PartnerMail>, RequestError> {
        self.readers()
            .read(|connection| {
                let Some(request) = one(connection, actor, request)? else {
                    return Ok(None);
                };
                super::asks::mail(connection, request).map(Some)
            })
            .map_err(unavailable)
    }

    fn send_ours(
        &self,
        actor: StaffId,
        command: RequestCommand,
    ) -> Result<Vec<Alert>, RequestError> {
        write(self, actor, command).map(|(_, alerts)| alerts)
    }

    fn write_request(
        &self,
        actor: StaffId,
        command: RequestCommand,
    ) -> Result<RequestId, RequestError> {
        write(self, actor, command).map(|(request, _)| request)
    }
}

/// Writes `command`: the request, and what the desk is told of a book of ours.
fn write(
    store: &ElzevirStore,
    actor: StaffId,
    command: RequestCommand,
) -> Result<(RequestId, Vec<Alert>), RequestError> {
    let command = WriteCommand::Interlibrary(InterlibraryCommand::Request(command));
    let pending = store
        .submit_as(actor.0, command)
        .map_err(|error| match error {
            SubmitError::Busy => RequestError::Busy,
            SubmitError::Closed => unavailable(error),
        })?;
    match pending.wait() {
        Ok(WriteOutput::Interlibrary(
            InterlibraryOutput::Request(request) | InterlibraryOutput::Placed(request, _),
        )) => Ok((request, Vec::new())),
        Ok(WriteOutput::Interlibrary(InterlibraryOutput::Ours(request, _, alerts))) => {
            Ok((request, alerts))
        }
        Ok(_) => Err(unavailable("another command's answer")),
        Err(CommandFailed::Rejected(WriteRefusal::Interlibrary(InterlibraryRefusal::Request(
            refusal,
        )))) => Err(refusal.into()),
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(RequestError::Denied),
        Err(failure) => Err(unavailable(failure)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_and_the_rule_place_each_request_alike() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE interlibrary_arrivals (request_id, item_id);
                 CREATE TABLE loans (item_id); CREATE TABLE returned_loans (item_id);",
            )
            .unwrap();
        for direction in Direction::ALL {
            for state in RequestState::ALL {
                let place: i64 = connection
                    .query_row(
                        &format!(
                            "SELECT {NEXT} FROM
                             (SELECT 1 AS id, 1 AS patron_id, ?1 AS direction, ?2 AS state) r"
                        ),
                        [direction.as_str(), state.as_str()],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(
                    Next::ALL.get(usize::try_from(place).unwrap()),
                    Some(&Next::of(direction, state, None)),
                    "{direction:?} {state:?}"
                );
            }
        }
    }
}
