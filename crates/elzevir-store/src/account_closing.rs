// SPDX-License-Identifier: GPL-3.0-or-later
//! Closing the accounts of patrons who did not change their mind, on `SQLite`
//! (docs/specs/opac/privacy-policy-consent.md, items 14 to 18).

use elzevir_app::account_closing::{AccountClosed, CloseAccount, ClosingCause};
use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::holds::HoldId;
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy_consent::{closed_enrolment_end, first_day_still_open};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::patrons::refused;
use crate::writer::WriteTx;
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Migration 262: the days to change one's mind, and when the account was closed for an
/// answer or a request; each column only when missing.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_settings::add_reflection_column(connection)?;
    for (table, sql) in [
        (
            "patron_policy_answers",
            "ALTER TABLE patron_policy_answers ADD COLUMN closed_at INTEGER",
        ),
        (
            "patron_erasure_requests",
            "ALTER TABLE patron_erasure_requests ADD COLUMN closed_at INTEGER",
        ),
    ] {
        let has: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = 'closed_at')",
            [table],
            |row| row.get(0),
        )?;
        if !has {
            connection.execute_batch(sql)?;
        }
    }
    Ok(())
}

/// The patrons whose answer or request of `cause` was made before `?1` and is still open to
/// a closing; `?2` narrows it to one patron.
const fn due_sql(cause: ClosingCause) -> &'static str {
    match cause {
        ClosingCause::PolicyRefused => {
            "SELECT a.patron_id FROM patron_policy_answers a
               JOIN patrons p ON p.id = a.patron_id
              WHERE a.accepted = 0 AND a.closed_at IS NULL AND a.answered_at < ?1
                AND p.anonymized_at IS NULL AND (?2 IS NULL OR a.patron_id = ?2)
              ORDER BY a.patron_id"
        }
        ClosingCause::ErasureAsked => {
            "SELECT r.patron_id FROM patron_erasure_requests r
               JOIN patrons p ON p.id = r.patron_id
              WHERE r.answered_at IS NULL AND r.closed_at IS NULL AND r.asked_at < ?1
                AND p.anonymized_at IS NULL AND (?2 IS NULL OR r.patron_id = ?2)
              ORDER BY r.patron_id"
        }
    }
}

/// The patrons whose days are over at `at`.
///
/// Koha: `Koha::Patrons::search_unsubscribed`
fn due(
    connection: &Connection,
    at: &Zoned,
    days: u32,
    cause: ClosingCause,
    only: Option<PatronId>,
) -> rusqlite::Result<Vec<PatronId>> {
    let start = first_day_still_open(at.date(), days)
        .and_then(|day| day.to_zoned(at.time_zone().clone()).ok());
    let Some(start) = start else {
        return Ok(Vec::new());
    };
    connection
        .prepare_cached(due_sql(cause))?
        .query_map(
            params![start.timestamp().as_second(), only.map(|patron| patron.0)],
            |row| Ok(PatronId(row.get(0)?)),
        )?
        .collect()
}

/// The preview of the choice: the accounts the next run closes with `days` (item 14); `asks`
/// says whether the library asks for the acceptance of its policy (item 18).
pub(crate) fn impact(
    connection: &Connection,
    at: &Zoned,
    days: u32,
    asks: bool,
) -> rusqlite::Result<Option<Impact>> {
    if days == 0 {
        return Ok(None);
    }
    let mut patrons = due(connection, at, days, ClosingCause::ErasureAsked, None)?;
    if asks {
        patrons.extend(due(
            connection,
            at,
            days,
            ClosingCause::PolicyRefused,
            None,
        )?);
    }
    patrons.sort_unstable();
    patrons.dedup();
    Ok(Some(Impact::AccountsToClose {
        accounts: u64::try_from(patrons.len()).unwrap_or(u64::MAX),
    }))
}

/// Closes the account inside the writer's transaction, when the days are over and the patron
/// did not change their mind (item 15).
///
/// Koha: `Koha::Patron::lock` with `expire` and `remove`
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    close: &CloseAccount,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let policy = tx.circulation_policy()?;
    let days = policy.unsubscribe_reflection_days().value;
    let asked = close.cause == ClosingCause::ErasureAsked || policy.policy_consent().value.asks();
    let stands = asked
        && !due(connection, &close.at, days, close.cause, Some(close.patron))
            .map_err(StoreError::from)?
            .is_empty();
    if !stands {
        return Err(refused(PatronRefusal::NoDetailRequest));
    }
    let holds = shut(connection, close).map_err(StoreError::from)?;
    Ok(PatronOutput::AccountClosed(AccountClosed {
        patron: close.patron,
        holds,
    }))
}

/// Ends the enrolment, cancels the holds and marks the answer or request.
fn shut(connection: &Connection, close: &CloseAccount) -> rusqlite::Result<Vec<HoldId>> {
    let patron = close.patron.0;
    let expires: String = connection.query_row(
        "SELECT expires FROM patrons WHERE id = ?1",
        [patron],
        |row| row.get(0),
    )?;
    let day: Date = expires.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })?;
    let end = closed_enrolment_end(day, close.at.date());
    if end != day {
        connection.execute(
            "UPDATE patrons SET expires = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![patron, end.to_string()],
        )?;
    }
    let holds = connection
        .prepare_cached("SELECT id, instance_id FROM holds WHERE patron_id = ?1 ORDER BY id")?
        .query_map([patron], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (hold, instance) in &holds {
        crate::hold_cancellation_notice::cancel(connection, *hold, None, &close.at)?;
        crate::holds::fix_priority(connection, *instance)?;
    }
    let mark = match close.cause {
        ClosingCause::PolicyRefused => {
            "UPDATE patron_policy_answers SET closed_at = ?2 WHERE patron_id = ?1"
        }
        ClosingCause::ErasureAsked => {
            "UPDATE patron_erasure_requests SET closed_at = ?2 WHERE patron_id = ?1"
        }
    };
    connection.execute(mark, params![patron, close.at.timestamp().as_second()])?;
    Ok(holds.into_iter().map(|(hold, _)| HoldId(hold)).collect())
}

impl ElzevirStore {
    /// The accounts the daily run closes at `at`; `policy_published` says whether the
    /// installation has the address of a policy, without which nobody is asked (item 18).
    ///
    /// # Errors
    /// [`StoreError`] when they cannot be read.
    pub fn accounts_to_close(
        &self,
        at: &Zoned,
        policy_published: bool,
    ) -> Result<Vec<CloseAccount>, StoreError> {
        let found = self.readers().read(|connection| -> rusqlite::Result<_> {
            let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
            let days = policy.unsubscribe_reflection_days().value;
            let mut found = Vec::new();
            for cause in [ClosingCause::PolicyRefused, ClosingCause::ErasureAsked] {
                if cause == ClosingCause::PolicyRefused
                    && !(policy_published && policy.policy_consent().value.asks())
                {
                    continue;
                }
                let patrons = due(connection, at, days, cause, None)?;
                found.extend(patrons.into_iter().map(|patron| CloseAccount {
                    patron,
                    cause,
                    at: at.clone(),
                }));
            }
            Ok(found)
        })?;
        Ok(found)
    }
}
