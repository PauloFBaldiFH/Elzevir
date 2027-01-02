// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.apply_retention` (docs/specs/circulation/lgpd.md, items 12 to 16): the history
//! older than the library keeps it loses its patron, patrons expired long ago are
//! anonymized, and old purchase suggestions go (docs/specs/acquisitions/suggestions.md,
//! item 28).

use std::collections::BTreeSet;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patrons::{PatronOutput, Retention, RetentionApplied};
use elzevir_app::tasks::Task;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Span;
use jiff::civil::Date;
use rusqlite::Connection;

use crate::{CommandFailed, StoreError};

/// The name of the run in `daily_runs`.
const RUN: &str = Task::Retention.as_str();
/// In `daily_runs` while the run of the day has patrons left to anonymize.
const REST: &str = "patrons.retention_rest";
/// Most patrons one command anonymizes, so that the desk writes between two of them.
const AT_ONCE: usize = 25;

/// Whether nothing stands in the way of anonymizing the patron `p`: no loan, no hold, no
/// money left open on the account, owed by them or to them, and nobody on file they answer
/// for (docs/specs/circulation/lgpd.md, item 14; Koha: `safe_to_delete`, which does not look
/// at a credit). A macro, so that both queries say it in one text.
macro_rules! free {
    () => {
        "NOT EXISTS (SELECT 1 FROM loans WHERE patron_id = p.id)
        AND NOT EXISTS (SELECT 1 FROM holds WHERE patron_id = p.id)
        AND NOT EXISTS (SELECT 1 FROM bookings WHERE patron_id = p.id)
        AND NOT EXISTS (SELECT 1 FROM account_lines
                        WHERE patron_id = p.id AND outstanding <> 0)
        AND NOT EXISTS (SELECT 1 FROM patron_guarantors g JOIN patrons d ON d.id = g.guarantee_id
                        WHERE g.guarantor_id = p.id AND d.anonymized_at IS NULL)"
    };
}

/// Expired patrons, the day given or before, not yet anonymized; whether each can be. `?2`
/// is a list of others to read as expired, whatever their day, or nothing.
const EXPIRED: &str = concat!(
    "SELECT p.id, ",
    free!(),
    "
     FROM patrons p
     WHERE p.anonymized_at IS NULL
       AND (p.expires <= ?1 OR p.id IN (SELECT value FROM json_each(?2)))
       AND (p.last_active_on IS NULL OR p.last_active_on <= ?1)
     ORDER BY p.id"
);

/// Patrons still in the waiting category of self-registration, enrolled before the day
/// given, not yet anonymized; whether each can be (docs/specs/opac/patron-account.md,
/// item 45).
const WAITING: &str = concat!(
    "SELECT p.id, ",
    free!(),
    "
     FROM patrons p
     WHERE p.anonymized_at IS NULL AND p.category_id = ?2 AND p.enrolled < ?1
     ORDER BY p.id"
);

/// The day `days` before `today`; `None` when the period reaches before the calendar.
pub(crate) fn before(today: Date, days: u32) -> Option<String> {
    let span = Span::new().try_days(i64::from(days)).ok()?;
    today.checked_sub(span).ok().map(|day| day.to_string())
}

/// Item 13 to 15, once a day: the same day again does nothing.
pub(crate) fn apply(
    connection: &Connection,
    policy: &CirculationPolicy,
    today: Date,
    retention: Retention,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let mut applied = RetentionApplied::default();
    if !crate::notices::first_run_today(connection, RUN, today).map_err(StoreError::from)? {
        if rest_of_today(connection, today).map_err(StoreError::from)? {
            applied.ran = true;
            anonymize_expired(connection, today, retention, &mut applied)?;
        }
        return Ok(PatronOutput::RetentionApplied(applied));
    }
    applied.ran = true;
    let kept_from = retention
        .reading_history_days
        .and_then(|days| before(today, days));
    // Items 35 to 38: the log, whether or not the library set a period.
    applied.log_lines = crate::patron_loan_log::apply(connection, kept_from.as_deref())?;
    crate::patron_loan_log::count_switched(connection)?;
    // Requests between libraries follow the reading history (interlibrary-loan.md, item 28).
    applied.history += crate::interlibrary::privacy::retain(connection, kept_from.as_deref())
        .map_err(StoreError::from)?;
    crate::offline::forget_identities(connection, today).map_err(StoreError::from)?;
    applied.report_results = crate::reports::library::kept::purge(connection, policy, today)
        .map_err(StoreError::from)?;
    // The searches of the accounts, whatever period the library set
    // (docs/specs/opac/own-searches.md, item 11).
    crate::kept_searches::purge(connection, today).map_err(StoreError::from)?;
    // Item 58: the names of who returned each Item last.
    applied.history +=
        crate::last_borrowers::retain(connection, policy, (today, kept_from.as_deref()))
            .map_err(StoreError::from)?;
    // Books at home, whatever period the library set for the rest (home-delivery.md, items 7
    // and 12).
    crate::home_delivery::retain(connection, policy, today).map_err(StoreError::from)?;
    // What other systems called (docs/specs/operations/staff-api.md, item 29).
    crate::system_accounts::delete_old_calls(connection, today).map_err(StoreError::from)?;
    // Works begun and left behind (docs/specs/repository/academic-output.md, item 18).
    crate::submissions::forget_drafts(connection, today).map_err(StoreError::from)?;
    crate::submissions::review::forget_files(connection, today).map_err(StoreError::from)?;
    crate::patron_activity::retain(connection, policy).map_err(StoreError::from)?;
    if let Some(cutoff) = kept_from {
        // Item 13: the stored moments start with the library's day, so the first ten
        // characters compare as dates.
        for sql in [
            "UPDATE returned_loans SET patron_id = NULL
             WHERE patron_id IS NOT NULL AND substr(returned_at, 1, 10) < ?1",
            "UPDATE ended_holds SET patron_id = NULL
             WHERE patron_id IS NOT NULL AND substr(ended_at, 1, 10) < ?1",
            "UPDATE ended_bookings SET patron_id = NULL
             WHERE patron_id IS NOT NULL AND substr(ended_at, 1, 10) < ?1",
        ] {
            applied.history += connection
                .execute(sql, [&cutoff])
                .map_err(StoreError::from)?;
        }
    }
    anonymize_expired(connection, today, retention, &mut applied)?;
    if let Some(cutoff) = retention
        .suggestions_days
        .and_then(|days| before(today, days))
    {
        // Suggestions, item 28: `managed_on` is the day of the last status change; one
        // never managed stays, as in Koha (`C4::Suggestions::DelSuggestionsOlderThan`).
        // One an order line names stays too, unlike Koha, so the line keeps its link.
        applied.suggestions = connection
            .execute(
                "DELETE FROM suggestions
                 WHERE status <> 'pending' AND managed_on IS NOT NULL AND managed_on < ?1
                   AND NOT EXISTS (SELECT 1 FROM order_line_suggestions o
                                   WHERE o.suggestion_id = suggestions.id)",
                [&cutoff],
            )
            .map_err(StoreError::from)?;
    }
    if let Some(cutoff) = retention.donor_days.and_then(|days| before(today, days)) {
        applied.donors = crate::donors::retain(connection, &cutoff).map_err(StoreError::from)?;
    }
    if retention.registration_requests
        && let Ok(start) = today.to_zoned(jiff::tz::TimeZone::UTC)
    {
        // Requests that ended before the day began (item 44); the writes delete the rest.
        crate::self_registration::delete_ended(connection, start.timestamp())?;
    }
    Ok(PatronOutput::RetentionApplied(applied))
}

/// Whether today's run left patrons to anonymize.
fn rest_of_today(connection: &Connection, today: Date) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM daily_runs WHERE name = ?1 AND day = ?2)")?
        .query_row([REST, &today.to_string()], |row| row.get(0))
}

/// The patrons expired long ago and those who waited too long, up to [`AT_ONCE`] of them;
/// whether others are left is kept for the next command.
fn anonymize_expired(
    connection: &Connection,
    today: Date,
    retention: Retention,
    applied: &mut RetentionApplied,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let mut room = AT_ONCE;
    if let Some(cutoff) = retention
        .anonymize_expired_days
        .and_then(|days| before(today, days))
    {
        let expired = candidates(connection, EXPIRED, rusqlite::params![cutoff, None::<&str>])?;
        applied.anonymized = anonymize_free(connection, &expired, &mut room, applied)?;
    }
    if let Some(waiting) = retention.waiting
        && let Some(cutoff) = before(today, waiting.days)
    {
        let patrons = candidates(
            connection,
            WAITING,
            rusqlite::params![cutoff, waiting.category.0],
        )?;
        applied.waiting = anonymize_free(connection, &patrons, &mut room, applied)?;
    }
    if applied.more {
        crate::notices::first_run_today(connection, REST, today).map_err(StoreError::from)?;
    } else {
        connection
            .execute("DELETE FROM daily_runs WHERE name = ?1", [REST])
            .map_err(StoreError::from)?;
    }
    Ok(())
}

/// How many of `patrons` the daily run would anonymize if their enrolment ended on `cutoff`
/// or before, by the same query (docs/specs/circulation/patron-batches.md, item 8a).
pub(crate) fn would_anonymize(
    connection: &Connection,
    patrons: &[PatronId],
    cutoff: Date,
) -> rusqlite::Result<usize> {
    let asked: BTreeSet<i64> = patrons.iter().map(|patron| patron.0).collect();
    let ids: Vec<String> = asked.iter().map(i64::to_string).collect();
    let mut statement = connection.prepare_cached(EXPIRED)?;
    let mut rows = statement.query(rusqlite::params![
        cutoff.to_string(),
        format!("[{}]", ids.join(","))
    ])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        if row.get(1)? && asked.contains(&row.get(0)?) {
            count += 1;
        }
    }
    Ok(count)
}

/// The patrons a query lists, with whether each can be anonymized.
fn candidates(
    connection: &Connection,
    sql: &str,
    values: impl rusqlite::Params,
) -> Result<Vec<(PatronId, bool)>, CommandFailed<WriteRefusal>> {
    let mut statement = connection.prepare_cached(sql).map_err(StoreError::from)?;
    let rows = statement
        .query_map(values, |row| Ok((PatronId(row.get(0)?), row.get(1)?)))
        .map_err(StoreError::from)?
        .collect::<rusqlite::Result<Vec<(PatronId, bool)>>>()
        .map_err(StoreError::from)?;
    Ok(rows)
}

/// Anonymizes the patrons that can be while there is `room`; how many were.
fn anonymize_free(
    connection: &Connection,
    patrons: &[(PatronId, bool)],
    room: &mut usize,
    applied: &mut RetentionApplied,
) -> Result<usize, CommandFailed<WriteRefusal>> {
    let free: Vec<PatronId> = patrons
        .iter()
        .filter_map(|(patron, free)| free.then_some(*patron))
        .collect();
    applied.kept += patrons.len() - free.len();
    applied.more |= free.len() > *room;
    let now = free.get(..*room).unwrap_or(&free);
    crate::patron_privacy::anonymize_all(connection, now)?;
    *room -= now.len();
    Ok(now.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_period_counts_back_from_the_day() {
        let today = jiff::civil::date(2026, 3, 1);
        assert_eq!(before(today, 1).as_deref(), Some("2026-02-28"));
        assert_eq!(before(today, 365).as_deref(), Some("2025-03-01"));
        assert_eq!(before(today, u32::MAX), None);
    }
}
