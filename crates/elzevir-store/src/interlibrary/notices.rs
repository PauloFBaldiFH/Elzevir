// SPDX-License-Identifier: GPL-3.0-or-later
//! What is told of a request between libraries: to the patron who asked, and to the library
//! (docs/specs/circulation/interlibrary-loan.md, section 7).

use elzevir_app::circulation_settings::Impact;
use elzevir_app::interlibrary::requests::RequestId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::interlibrary_notices::{Reach, RequestNotice};
use elzevir_domain::notice::Transport;
use elzevir_domain::opac_policy::OpacPolicy;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::hold_placed_notices::given;
use crate::notice_destinations::{NewNotice, destinations, insert_notice};

/// Where the message goes, by each transport the patron wants and has an address for; and
/// why it goes nowhere (item 61).
fn ways(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Result<Vec<(Transport, String)>, Reach>> {
    let wanted = connection
        .query_row_cached(
            "SELECT email, sms FROM due_notice_preferences
             WHERE patron_id = ?1 AND kind = 'REQUEST'",
            [patron.0],
            |row| {
                Ok(Transports {
                    email: row.get(0)?,
                    sms: row.get(1)?,
                })
            },
        )
        .optional()?;
    let Some(by) = wanted else {
        return Ok(Err(Reach::Unwanted));
    };
    let found: Vec<_> = destinations(connection, patron, by)?
        .into_iter()
        .filter_map(|(transport, to)| to.map(|to| (transport, to)))
        .collect();
    Ok(if found.is_empty() {
        Err(Reach::NoAddress)
    } else {
        Ok(found)
    })
}

/// Whether the patron can be told.
pub(super) fn reach(connection: &Connection, patron: PatronId) -> rusqlite::Result<Reach> {
    Ok(ways(connection, patron)?.map_or_else(|why| why, |_| Reach::Reached))
}

/// Queues one message, with what it says of the request.
fn queue(
    connection: &Connection,
    (request, said): (RequestId, &str),
    notice: &NewNotice<'_>,
    at: &Zoned,
) -> rusqlite::Result<()> {
    let queued = insert_notice(connection, notice, at)?;
    connection
        .execute_cached(
            "INSERT INTO notice_requests (notice_id, request_id, title, author, said)
             SELECT ?1, id, title, author, ?3 FROM interlibrary_requests WHERE id = ?2",
            params![queued, request.0, said],
        )
        .map(drop)
}

/// The branch of the request, where the book is picked up (item 62).
fn branch_of(connection: &Connection, request: RequestId) -> rusqlite::Result<i64> {
    connection.query_row_cached(
        "SELECT branch_id FROM interlibrary_requests WHERE id = ?1",
        [request.0],
        |row| row.get(0),
    )
}

/// Tells `patron` of their request, when they want it and are reached; says whether they are.
///
/// Koha: `Koha::ILL::Request::send_patron_notice`.
pub(super) fn tell_patron(
    connection: &Connection,
    (request, patron): (RequestId, PatronId),
    (notice, said): (RequestNotice, &str),
    at: &Zoned,
) -> rusqlite::Result<Reach> {
    let ways = match ways(connection, patron)? {
        Ok(ways) => ways,
        Err(why) => return Ok(why),
    };
    let branch = branch_of(connection, request)?;
    for (transport, to) in ways {
        let one = NewNotice {
            patron,
            kind: notice.as_str(),
            branch,
            transport,
            to: Some(&to),
        };
        queue(connection, (request, said), &one, at)?;
    }
    Ok(Reach::Reached)
}

/// The address the library reads the messages about requests of `branch` at: the one the
/// branch has only for them, the one the library chose, or that of the branch (item 64).
fn library_address(
    connection: &Connection,
    choices: &OpacPolicy,
    branch: i64,
) -> rusqlite::Result<Option<String>> {
    let (for_requests, of_branch): (Option<String>, Option<String>) = connection.query_row_cached(
        "SELECT requests_email, email FROM branches WHERE id = ?1",
        [branch],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let chosen = &choices.request_mail_address().value;
    Ok(given(for_requests.as_deref())
        .or_else(|| given(Some(chosen)))
        .or_else(|| given(of_branch.as_deref()))
        .map(ToOwned::to_owned))
}

/// Where a partner answers what is asked for a request of `branch` (item 70).
///
/// Koha: `Koha::Library::inbound_ill_address`.
pub(super) fn answers_to(
    connection: &Connection,
    branch: BranchId,
) -> rusqlite::Result<Option<String>> {
    library_address(connection, &super::own::portal(connection)?, branch.0)
}

/// Tells the library what `patron` did with their request, when it asks for that. A message
/// that still waits says the last thing, and does not go twice.
///
/// Koha: `Koha::ILL::Request::send_staff_notice`, with `ILLSendStaffNotices`.
pub(super) fn tell_library(
    connection: &Connection,
    (request, patron): (RequestId, PatronId),
    (notice, said): (RequestNotice, &str),
    at: &Zoned,
) -> rusqlite::Result<()> {
    let choices = super::own::portal(connection)?;
    if !choices.request_mails().value.has(notice) {
        return Ok(());
    }
    let waiting = connection.execute_cached(
        "UPDATE notice_requests SET said = ?3
         WHERE request_id = ?1 AND notice_id IN
             (SELECT id FROM notices WHERE status = 'pending' AND kind = ?2)",
        params![request.0, notice.as_str(), said],
    )?;
    if waiting > 0 {
        return Ok(());
    }
    let branch = branch_of(connection, request)?;
    let Some(to) = library_address(connection, &choices, branch)? else {
        return Ok(());
    };
    let one = NewNotice {
        patron,
        kind: notice.as_str(),
        branch,
        transport: Transport::Email,
        to: Some(&to),
    };
    queue(connection, (request, said), &one, at)
}

/// Where a message to the library about a request goes when it is sent again.
pub(crate) fn address_again(
    connection: &Connection,
    notice: i64,
) -> rusqlite::Result<Option<String>> {
    let branch = connection.query_row_cached(
        "SELECT branch_id FROM notices WHERE id = ?1",
        [notice],
        |row| row.get(0),
    )?;
    library_address(connection, &super::own::portal(connection)?, branch)
}

/// The branches whose requests the library would not hear of, while it chose no address
/// (item 64).
pub(crate) fn mail_impact(connection: &Connection) -> rusqlite::Result<Option<Impact>> {
    let choices = super::own::portal(connection)?;
    if given(Some(&choices.request_mail_address().value)).is_some() {
        return Ok(None);
    }
    connection
        .query_row(
            "SELECT count(*), count(*) FILTER (
                        WHERE trim(coalesce(email, '')) = ''
                          AND trim(coalesce(requests_email, '')) = '')
             FROM branches",
            [],
            |row| {
                Ok(Impact::BranchesWithoutEmail {
                    branches: super::count_at(row, 0)?,
                    without: super::count_at(row, 1)?,
                })
            },
        )
        .map(Some)
}
