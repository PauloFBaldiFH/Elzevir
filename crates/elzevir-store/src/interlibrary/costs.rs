// SPDX-License-Identifier: GPL-3.0-or-later
//! The terms a request accepts, what it costs, and what the patron is charged for it
//! (docs/specs/circulation/interlibrary-loan.md, section 9).

use elzevir_app::interlibrary::requests::{ChargeMade, RequestId, RequestRefusal, TermsKept};
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary::RequestKind;
use elzevir_domain::interlibrary_terms::Accepted;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::request_reads::a_day_at;
use super::requests::{Failed, at, refused, storage};
use crate::WriteTx;
use crate::cached::CachedStatements;

/// The text accepted, as it is kept, and the answer; `None` when the library asks nothing
/// for `kind`.
///
/// Koha: `Koha::ILL::Request::Workflow::TypeDisclaimer::after_request_created`.
pub(super) fn accepted(
    connection: &Connection,
    kind: RequestKind,
    given: Option<&Accepted>,
) -> Result<Option<(i64, String)>, Failed> {
    let choices = super::own::portal(connection).map_err(storage)?;
    let Some(terms) = choices.request_terms(kind) else {
        return Ok(None);
    };
    let Some(answer) = given.and_then(|given| terms.accepted_by(given)) else {
        return Err(refused(RequestRefusal::TermsToAccept(terms)));
    };
    let kept = keep(connection, terms.text()).map_err(storage)?;
    Ok(Some((kept, answer.to_owned())))
}

/// The number of `text`, kept once.
fn keep(connection: &Connection, text: &str) -> rusqlite::Result<i64> {
    connection.execute_cached(
        "INSERT OR IGNORE INTO interlibrary_terms (text) VALUES (?1)",
        [text],
    )?;
    connection.query_row_cached(
        "SELECT id FROM interlibrary_terms WHERE text = ?1",
        [text],
        |row| row.get(0),
    )
}

/// Writes what a request costs and what was paid, in any state (item 80).
pub(super) fn price(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    (cost, paid): (Option<Money>, Option<Money>),
) -> Result<RequestId, Failed> {
    let kept = at(tx, read)?;
    if [cost, paid]
        .into_iter()
        .flatten()
        .any(|amount| amount.0 < 0)
    {
        return Err(refused(RequestRefusal::BadAmount));
    }
    tx.connection()
        .execute_cached(
            "UPDATE interlibrary_requests
             SET cost = ?2, paid = ?3, row_version = row_version + 1 WHERE id = ?1",
            params![kept.id.0, cost.map(|cost| cost.0), paid.map(|paid| paid.0)],
        )
        .map_err(storage)?;
    Ok(kept.id)
}

/// The terms accepted for `request` (item 78).
pub(super) fn terms(
    connection: &Connection,
    request: RequestId,
) -> rusqlite::Result<Option<TermsKept>> {
    connection
        .prepare_cached(
            "SELECT r.terms_on, k.text, r.terms_answer FROM interlibrary_requests r
             JOIN interlibrary_terms k ON k.id = r.terms_id WHERE r.id = ?1",
        )?
        .query_row([request.0], |row| {
            Ok(TermsKept {
                on: a_day_at(row, 0)?,
                text: row.get(1)?,
                answer: row.get(2)?,
            })
        })
        .optional()
}

/// What the patron was charged for `request`, the first one first (item 81).
pub(super) fn charges(
    connection: &Connection,
    request: RequestId,
) -> rusqlite::Result<Vec<ChargeMade>> {
    connection
        .prepare_cached(
            "SELECT substr(a.created_at, 1, 10), a.amount, a.outstanding
             FROM interlibrary_charges c JOIN account_lines a ON a.id = c.line_id
             WHERE c.request_id = ?1 ORDER BY a.id",
        )?
        .query_map([request.0], |row| {
            Ok(ChargeMade {
                on: a_day_at(row, 0)?,
                amount: Money(row.get(1)?),
                owed: Money(row.get(2)?),
            })
        })?
        .collect()
}
