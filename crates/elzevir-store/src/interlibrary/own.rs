// SPDX-License-Identifier: GPL-3.0-or-later
//! What patrons ask of other libraries on the OPAC, and the limits of every request
//! (docs/specs/circulation/interlibrary-loan.md, section 6).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::interlibrary::own::{AskStanding, OwnCommand, OwnRequest, OwnRequests, gives_up};
use elzevir_app::interlibrary::requests::{
    Asker, RequestDetails, RequestError, RequestField, RequestId, RequestRefusal, WorkAsked,
};
use elzevir_app::interlibrary::{InterlibraryCommand, InterlibraryOutput, InterlibraryRefusal};
use elzevir_domain::catalog::{BranchId, Money, PolicyId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::expired_patron::OwnAction;
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState, Step, after};
use elzevir_domain::interlibrary_limits::{
    AskBar, Counted, KINDS, LimitReached, category_asks, limit_reached,
};
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::interlibrary_terms::Accepted;
use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::request_reads::{a_day_at, day_at, kind_at, place, place_at, state_at};
use super::requests::{Failed, New, refused, storage};
use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, SubmitError, WriteTx};

/// The rules of who asks and how many.
fn rules(connection: &Connection) -> rusqlite::Result<Vec<CirculationRule>> {
    let mut statement = connection.prepare_cached(
        "SELECT branch_id, category_id, policy_id, value FROM circulation_rules WHERE kind = ?1",
    )?;
    let mut found = Vec::new();
    for kind in KINDS {
        let of_kind = statement.query_map([kind.koha_name()], |row| {
            Ok(CirculationRule {
                kind,
                scope: RuleScopeKey {
                    branch: row.get::<_, Option<i64>>(0)?.map(BranchId),
                    category: row.get::<_, Option<i64>>(1)?.map(PatronCategoryId),
                    policy: row.get::<_, Option<i64>>(2)?.map(PolicyId),
                },
                value: row.get(3)?,
            })
        })?;
        for rule in of_kind {
            found.push(rule?);
        }
    }
    Ok(found)
}

/// The names, as a JSON list, of the states `chosen` picks.
fn states(chosen: impl Fn(RequestState) -> bool) -> String {
    let names: Vec<&str> = RequestState::ALL
        .into_iter()
        .filter(|state| chosen(*state))
        .map(RequestState::as_str)
        .collect();
    serde_json::Value::from(names).to_string()
}

/// How many requests of ours there are, open and in the year of `on`, of `patron` and at
/// `branch` (item 51).
fn counted(
    connection: &Connection,
    patron: PatronId,
    branch: BranchId,
    on: Date,
) -> rusqlite::Result<Counted> {
    let open = states(RequestState::is_open);
    let undone = states(|state| matches!(state, RequestState::Refused | RequestState::Cancelled));
    let year = format!("{:04}", on.year());
    let count = |whose: &str, id: i64| {
        // `whose` is one of the two columns below, never external text.
        connection
            .prepare_cached(&format!(
                "SELECT coalesce(sum(state IN (SELECT value FROM json_each(?2))
                                     AND NOT (state = 'asked' AND over_limit = 1)), 0),
                        coalesce(sum(substr(asked_on, 1, 4) = ?4
                                     AND state NOT IN (SELECT value FROM json_each(?3))), 0)
                 FROM interlibrary_requests WHERE {whose} = ?1 AND direction = 'ours'
                     AND shelf = 0"
            ))?
            .query_row(params![id, open, undone, year], |row| {
                Ok([row.get(0)?, row.get(1)?])
            })
    };
    Ok(Counted {
        patron: count("patron_id", patron.0)?,
        branch: count("branch_id", branch.0)?,
    })
}

/// The limit one more request of `patron`, picked up at `branch`, has no room under.
pub(super) fn reached(
    connection: &Connection,
    patron: PatronId,
    branch: BranchId,
    on: Date,
) -> rusqlite::Result<Option<LimitReached>> {
    let rules = rules(connection)?;
    let category = connection
        .prepare_cached("SELECT category_id FROM patrons WHERE id = ?1")?
        .query_row([patron.0], |row| row.get(0).map(PatronCategoryId))
        .optional()?;
    let Some(category) = category else {
        return Ok(None);
    };
    let counted = counted(connection, patron, branch, on)?;
    Ok(limit_reached(&rules, (category, branch), counted))
}

/// The branch of `patron`, and why they do not ask on their own; `None` when they are not
/// there.
fn standing(
    connection: &Connection,
    policy: &CirculationPolicy,
    patron: PatronId,
    today: Date,
) -> rusqlite::Result<Option<(BranchId, Option<AskBar>)>> {
    let found = connection
        .prepare_cached(
            "SELECT category_id, branch_id, expires FROM patrons
             WHERE id = ?1 AND anonymized_at IS NULL",
        )?
        .query_row([patron.0], |row| {
            Ok((
                PatronCategoryId(row.get(0)?),
                BranchId(row.get(1)?),
                day_at(row, 2)?,
            ))
        })
        .optional()?;
    let Some((category, branch, expires)) = found else {
        return Ok(None);
    };
    let closed = policy.expired_patron_may_not().value;
    let ended = expires.filter(|day| *day < today && closed.contains(OwnAction::AskElsewhere));
    let bar = if category_asks(&rules(connection)?, category) {
        ended.map(AskBar::Expired)
    } else {
        Some(AskBar::Category)
    };
    Ok(Some((branch, bar)))
}

pub(super) fn portal(connection: &Connection) -> rusqlite::Result<OpacPolicy> {
    // Neither choice has a key in the file.
    let row = crate::policy::opac_row(connection)?;
    Ok(OpacPolicy::resolve(&OpacFile::default(), &row))
}

/// Applies one command.
pub(super) fn apply(tx: &WriteTx<'_>, command: &OwnCommand) -> Result<InterlibraryOutput, Failed> {
    let request = match command {
        OwnCommand::Ask {
            patron,
            kind,
            details,
            on,
            terms,
        } => ask(tx, *patron, (*kind, details, terms.as_ref()), *on),
        OwnCommand::GiveUp {
            patron,
            request,
            on,
            at,
        } => {
            let done = give_up(tx, *patron, *request, *on)?;
            tell(tx, *patron, done, (RequestNotice::GivenUp, ""), at.as_ref())
        }
        OwnCommand::Say {
            patron,
            request,
            note,
            at,
        } => {
            let Some(note) = say(tx, *patron, *request, note)? else {
                return Ok(InterlibraryOutput::Request(*request));
            };
            let said = (RequestNotice::NoteChanged, note.as_str());
            tell(tx, *patron, *request, said, at.as_ref())
        }
    }?;
    Ok(InterlibraryOutput::Request(request))
}

/// Tells the library, when the command says the moment.
fn tell(
    tx: &WriteTx<'_>,
    patron: Option<PatronId>,
    request: RequestId,
    said: (RequestNotice, &str),
    at: Option<&Zoned>,
) -> Result<RequestId, Failed> {
    if let (Some(patron), Some(at)) = (patron, at) {
        super::notices::tell_library(tx.connection(), (request, patron), said, at)
            .map_err(storage)?;
    }
    Ok(request)
}

fn ask(
    tx: &WriteTx<'_>,
    patron: Option<PatronId>,
    (kind, details, terms): (RequestKind, &RequestDetails, Option<&Accepted>),
    on: Date,
) -> Result<RequestId, Failed> {
    let connection = tx.connection();
    let patron = patron.ok_or_else(|| refused(RequestRefusal::UnknownPatron))?;
    let policy = tx.circulation_policy()?;
    let (_, bar) = standing(connection, &policy, patron, on)
        .map_err(storage)?
        .ok_or_else(|| refused(RequestRefusal::UnknownPatron))?;
    if let Some(bar) = bar {
        return Err(refused(RequestRefusal::MayNotAsk(bar)));
    }
    let choices = portal(connection).map_err(storage)?;
    let over = reached(connection, patron, details.branch, on).map_err(storage)?;
    if let Some(limit) = over.filter(|_| !choices.over_limit_waits().value) {
        return Err(refused(RequestRefusal::OverLimit(limit)));
    }
    let state = if over.is_none() && choices.approved_at_once().value {
        RequestState::Approved
    } else {
        RequestState::Asked
    };
    let new = New {
        asker: Asker::Patron(Some(patron)),
        kind,
        state,
        portal: Some(over.is_some()),
        terms,
    };
    super::requests::insert(tx, &new, details, on)
}

/// The state and direction of a request of `patron`. That of another is answered as one
/// that is not there.
fn mine(
    connection: &Connection,
    patron: Option<PatronId>,
    request: RequestId,
) -> Result<(RequestKind, RequestState, bool), Failed> {
    connection
        .query_row_cached(
            "SELECT kind, state, cancel_asked_on IS NOT NULL FROM interlibrary_requests
             WHERE id = ?1 AND patron_id = ?2 AND shelf = 0",
            params![request.0, patron.map(|patron| patron.0)],
            |row| Ok((kind_at(row, 0)?, state_at(row, 1)?, row.get(2)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(RequestRefusal::Unknown))
}

/// The patron wants it no more: what no partner was asked for ends, and for the rest the
/// staff is told (item 54).
fn give_up(
    tx: &WriteTx<'_>,
    patron: Option<PatronId>,
    request: RequestId,
    on: Date,
) -> Result<RequestId, Failed> {
    let (kind, state, given_up) = mine(tx.connection(), patron, request)?;
    if given_up || !gives_up(state) {
        let step = Step::Cancel;
        return Err(refused(RequestRefusal::NotNow { step, state }));
    }
    let next = match state {
        RequestState::Asked | RequestState::Approved => {
            after((Direction::Ours, kind), state, Step::Cancel).unwrap_or(state)
        }
        _ => state,
    };
    tx.connection()
        .execute_cached(
            "UPDATE interlibrary_requests
             SET cancel_asked_on = ?2, state = ?3, finished_on = ?4, over_limit = 0,
                 label = '', public_label = '', row_version = row_version + 1
             WHERE id = ?1",
            params![
                request.0,
                on.to_string(),
                next.as_str(),
                (!next.is_open()).then(|| on.to_string())
            ],
        )
        .map_err(storage)?;
    Ok(request)
}

/// Changes what the patron tells the library (item 55), and gives what it says from now on;
/// nothing when it said that already.
///
/// Koha: `opac/opac-illrequests.pl`, `cud-update`.
fn say(
    tx: &WriteTx<'_>,
    patron: Option<PatronId>,
    request: RequestId,
    note: &str,
) -> Result<Option<String>, Failed> {
    let (_, state, _) = mine(tx.connection(), patron, request)?;
    if !state.is_open() {
        return Err(refused(RequestRefusal::Ended(state)));
    }
    let note = RequestField::Note.checked(note).map_err(refused)?;
    let changed = tx
        .connection()
        .execute_cached(
            "UPDATE interlibrary_requests
             SET patron_note = ?2, row_version = row_version + 1
             WHERE id = ?1 AND patron_note <> ?2",
            params![request.0, note],
        )
        .map_err(storage)?;
    Ok((changed > 0).then_some(note))
}

const OWN: &str = concat!(
    "SELECT r.id, r.kind, r.state, ",
    place!(),
    ", r.title, r.author, r.publisher, r.year, r.edition, r.number, r.container, r.volume,
        r.issue, r.pages, b.name, r.asked_on, r.needed_by, r.patron_note, r.reason,
        r.over_limit, r.cancel_asked_on, r.terms_on, r.terms_answer,
        (SELECT sum(a.amount) FROM interlibrary_charges c JOIN account_lines a
             ON a.id = c.line_id WHERE c.request_id = r.id),
        (SELECT sum(a.outstanding) FROM interlibrary_charges c JOIN account_lines a
             ON a.id = c.line_id WHERE c.request_id = r.id),
        r.public_label
     FROM interlibrary_requests r JOIN branches b ON b.id = r.branch_id
     WHERE r.patron_id = ?1 AND r.shelf = 0
     ORDER BY r.finished_on IS NOT NULL, r.asked_on DESC, r.id DESC"
);

fn own(connection: &Connection, patron: PatronId) -> rusqlite::Result<Vec<OwnRequest>> {
    connection
        .prepare_cached(OWN)?
        .query_map([patron.0], |row| {
            Ok(OwnRequest {
                id: RequestId(row.get(0)?),
                kind: kind_at(row, 1)?,
                state: state_at(row, 2)?,
                label: row.get(25)?,
                place: place_at(row, 3)?,
                work: WorkAsked {
                    title: row.get(4)?,
                    author: row.get(5)?,
                    publisher: row.get(6)?,
                    year: row.get(7)?,
                    edition: row.get(8)?,
                    number: row.get(9)?,
                    container: row.get(10)?,
                    volume: row.get(11)?,
                    issue: row.get(12)?,
                    pages: row.get(13)?,
                },
                branch: row.get(14)?,
                asked_on: a_day_at(row, 15)?,
                needed_by: day_at(row, 16)?,
                note: row.get(17)?,
                reason: row.get(18)?,
                over_limit: row.get(19)?,
                given_up_on: day_at(row, 20)?,
                terms: day_at(row, 21)?.zip(row.get(22)?),
                charged: row
                    .get::<_, Option<i64>>(23)?
                    .map(Money)
                    .zip(row.get::<_, Option<i64>>(24)?.map(Money)),
            })
        })?
        .collect()
}

fn unavailable(error: impl std::fmt::Display) -> RequestError {
    RequestError::Unavailable(error.to_string())
}

impl OwnRequests for ElzevirStore {
    fn may_ask(&self, patron: PatronId, today: Date) -> Result<Option<AskStanding>, RequestError> {
        self.readers()
            .read(|connection| {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                let Some((branch, bar)) = standing(connection, &policy, patron, today)? else {
                    return Ok(None);
                };
                Ok(Some(AskStanding {
                    branch,
                    bar,
                    reached: reached(connection, patron, branch, today)?,
                    past_limit_waits: portal(connection)?.over_limit_waits().value,
                }))
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn own_requests(&self, patron: PatronId) -> Result<Vec<OwnRequest>, RequestError> {
        self.readers()
            .read(|connection| own(connection, patron))
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn write_own(&self, command: OwnCommand) -> Result<RequestId, RequestError> {
        let command = WriteCommand::Interlibrary(InterlibraryCommand::Own(command));
        let pending = self.submit(command).map_err(|error| match error {
            SubmitError::Busy => RequestError::Busy,
            SubmitError::Closed => unavailable(error),
        })?;
        match pending.wait() {
            Ok(WriteOutput::Interlibrary(InterlibraryOutput::Request(request))) => Ok(request),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Interlibrary(
                InterlibraryRefusal::Request(refusal),
            ))) => Err(refusal.into()),
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
