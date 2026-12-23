// SPDX-License-Identifier: GPL-3.0-or-later
//! `patron_restrictions`: suspensions of a patron, restrictions for overdue notices and the
//! ones the staff place (docs/specs/circulation/suspension.md,
//! docs/specs/circulation/notices.md; the staff's commands are in `manual_restrictions`).

use elzevir_app::restrictions::{
    HeldRestriction, RestrictionCause, RestrictionId, StaffRestriction,
};
use elzevir_domain::patron::PatronId;
use elzevir_domain::suspension::{RestrictionKind, SuspensionEnd, restricted_until};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

/// The stored kind of a restriction the staff placed; the others are the rules'
/// ([`RestrictionKind`]).
const MANUAL: &str = "MANUAL";

/// A patron's suspension: how long it lasts, `None` until it is lifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Suspension {
    id: i64,
    pub(crate) expires: Option<Date>,
}

impl Suspension {
    /// The suspension still holds on `day` (Koha: `Koha::Patron::is_debarred`).
    pub(crate) fn holds_on(self, day: Date) -> bool {
        self.expires.is_none_or(|expires| expires > day)
    }
}

/// The patron's suspension, whether it still holds or not.
pub(crate) fn suspension(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Option<Suspension>> {
    connection
        .query_row(
            "SELECT id, expires FROM patron_restrictions
             WHERE patron_id = ?1 AND kind = 'SUSPENSION'",
            [patron.0],
            |row| {
                let expires: Option<String> = row.get(1)?;
                let expires = expires
                    .map(|expires| expires.parse::<Date>())
                    .transpose()
                    .map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            1,
                            rusqlite::types::Type::Text,
                            error.into(),
                        )
                    })?;
                Ok(Suspension {
                    id: row.get(0)?,
                    expires,
                })
            },
        )
        .optional()
}

/// Suspends the patron until `until`, or keeps the current suspension when it ends later,
/// and returns when the suspension ends now.
///
/// A suspension without an end is replaced, as Koha does (it only compares two dates).
///
/// Koha: `Koha::Patron::Debarments::AddUniqueDebarment`.
pub(crate) fn suspend(
    connection: &Connection,
    patron: PatronId,
    until: Date,
    created_at: &str,
) -> rusqlite::Result<Date> {
    if let Some(current) = suspension(connection, patron)? {
        let until = current.expires.map_or(until, |expires| expires.max(until));
        connection.execute(
            "UPDATE patron_restrictions SET expires = ?2 WHERE id = ?1",
            params![current.id, until.to_string()],
        )?;
        return Ok(until);
    }
    connection.execute(
        "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at)
         VALUES (?1, 'SUSPENSION', ?2, ?3)",
        params![patron.0, until.to_string(), created_at],
    )?;
    Ok(until)
}

fn malformed(
    column: usize,
    error: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
}

/// When a stored restriction ends.
fn end(expires: Option<String>) -> rusqlite::Result<SuspensionEnd> {
    expires.map_or(Ok(SuspensionEnd::WhenLifted), |day| {
        day.parse()
            .map(SuspensionEnd::Day)
            .map_err(|error| malformed(1, error))
    })
}

/// The patron's restrictions that still hold on `day`: the ones of the rules by kind, then
/// the staff's, oldest first, each with the account that placed it.
pub(crate) fn restrictions(
    connection: &Connection,
    patron: PatronId,
    day: Date,
) -> rusqlite::Result<Vec<HeldRestriction>> {
    let mut statement = connection.prepare_cached(
        "SELECT r.kind, r.expires, r.id, r.type_name, r.reason, r.patron_text,
                (SELECT s.login FROM staff_accounts s WHERE s.id = r.staff_id),
                substr(r.created_at, 1, 10)
         FROM patron_restrictions r
         WHERE r.patron_id = ?1 AND (r.expires IS NULL OR r.expires > ?2)
         ORDER BY r.kind = 'MANUAL', r.kind, r.id",
    )?;
    statement
        .query_map(params![patron.0, day.to_string()], |row| {
            let kind: String = row.get(0)?;
            let cause = if kind == MANUAL {
                RestrictionCause::Staff(StaffRestriction {
                    id: RestrictionId(row.get(2)?),
                    type_name: row.get(3)?,
                    reason: row.get(4)?,
                    patron_text: row.get(5)?,
                    placed_by: row.get(6)?,
                    placed_on: row
                        .get::<_, String>(7)?
                        .parse()
                        .map_err(|error: jiff::Error| malformed(7, error))?,
                })
            } else {
                RestrictionCause::Rule(
                    RestrictionKind::from_name(&kind)
                        .ok_or_else(|| malformed(0, "unknown restriction"))?,
                )
            };
            Ok(HeldRestriction {
                cause,
                end: end(row.get(1)?)?,
            })
        })?
        .collect()
}

/// Until when the patron may not borrow on `day`, all restrictions together; `None` when
/// none holds (Koha: `Koha::Patron::is_debarred`).
pub(crate) fn restricted(
    connection: &Connection,
    patron: PatronId,
    day: Date,
) -> rusqlite::Result<Option<SuspensionEnd>> {
    let mut statement = connection.prepare_cached(
        "SELECT expires FROM patron_restrictions
         WHERE patron_id = ?1 AND (expires IS NULL OR expires > ?2)",
    )?;
    let ends = statement
        .query_map(params![patron.0, day.to_string()], |row| end(row.get(0)?))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(restricted_until(ends))
}

/// Restricts the patron for overdue notices until the staff lift it; a patron already
/// restricted for them stays as is.
///
/// Koha: `AddUniqueDebarment` with type `OVERDUES` and no expiration, from
/// `overdue_notices.pl`.
pub(crate) fn restrict_for_overdues(
    connection: &Connection,
    patron: PatronId,
    created_at: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT OR IGNORE INTO patron_restrictions (patron_id, kind, expires, created_at)
         VALUES (?1, 'OVERDUES', NULL, ?2)",
        params![patron.0, created_at],
    )?;
    Ok(())
}

/// Lifts the patron's restriction of this kind; whether there was one.
///
/// Koha: `Koha::Patron::Debarments::DelUniqueDebarment`.
pub(crate) fn lift(
    connection: &Connection,
    patron: PatronId,
    kind: RestrictionKind,
) -> rusqlite::Result<bool> {
    Ok(connection.execute(
        "DELETE FROM patron_restrictions WHERE patron_id = ?1 AND kind = ?2",
        params![patron.0, kind.as_str()],
    )? > 0)
}
