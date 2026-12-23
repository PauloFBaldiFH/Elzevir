// SPDX-License-Identifier: GPL-3.0-or-later
//! `patron_restrictions`: suspensions of a patron, restrictions for overdue notices and for
//! notices that failed, and the ones the staff place
//! (docs/specs/circulation/suspension.md, docs/specs/circulation/notices.md; the staff's
//! commands are in `manual_restrictions`).

use elzevir_app::circulation_settings::Impact;
use elzevir_app::restrictions::{
    HeldRestriction, RestrictionCause, RestrictionId, StaffRestriction,
};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy};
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

/// Restricts the patron whose notice just failed because of their own address, until the
/// staff lift it, when the library chose so; a patron already restricted for it stays as is
/// (docs/specs/circulation/notices.md, items 17a to 17c).
///
/// Koha: `Koha::Patron::Debarments::AddUniqueDebarment` with type
/// `NOTICE_FAILURE_SUSPENSION`, from `misc/cronjobs/restrict_patrons_with_failed_notices.pl`
/// and `Koha::Notice::Message::restrict_patron_when_notice_fails`.
pub(crate) fn restrict_for_failed_notice(
    connection: &Connection,
    patron: PatronId,
    created_at: &str,
) -> rusqlite::Result<()> {
    // `elzevir.toml` has no key for this choice, so the saved row decides alone.
    let row = crate::policy::circulation_row(connection)?;
    let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
    if !policy.restrict_failed_notices().value {
        return Ok(());
    }
    connection.execute(
        "INSERT OR IGNORE INTO patron_restrictions (patron_id, kind, expires, created_at)
         VALUES (?1, ?2, NULL, ?3)",
        params![patron.0, RestrictionKind::FailedNotice.as_str(), created_at],
    )?;
    Ok(())
}

/// The patrons whom the choice would restrict at their next notice: they asked for one by
/// e-mail or on the phone, and their record has no address for it.
pub(crate) fn impact(connection: &Connection) -> rusqlite::Result<Impact> {
    // The address is the one the library's choice picks among the two (patrons.md, item 76).
    let choice = crate::notice_destinations::notice_email(connection)?;
    let mut statement = connection.prepare_cached(
        "SELECT max(w.email), max(w.sms), p.email, p.second_email,
                trim(coalesce(p.mobile_number, '')) = ''
           FROM due_notice_preferences w JOIN patrons p ON p.id = w.patron_id
          GROUP BY p.id",
    )?;
    let mut rows = statement.query([])?;
    let mut patrons = 0;
    while let Some(row) = rows.next()? {
        let (by_email, by_phone): (bool, bool) = (row.get(0)?, row.get(1)?);
        let (first, second): (Option<String>, Option<String>) = (row.get(2)?, row.get(3)?);
        let no_phone: bool = row.get(4)?;
        let no_email = choice.pick(first.as_deref(), second.as_deref()).is_none();
        if (by_email && no_email) || (by_phone && no_phone) {
            patrons += 1;
        }
    }
    Ok(Impact::PatronsWithoutAddress { patrons })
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
