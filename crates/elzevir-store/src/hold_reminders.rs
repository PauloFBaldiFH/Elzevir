// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily run that reminds patrons of holds still waiting for pickup
//! (docs/specs/circulation/hold-reminder.md).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::tasks::{Task, Unread};
use elzevir_domain::due_notice::Transports;
use elzevir_domain::expiry_notice::{Reach, ways};
use elzevir_domain::hold_reminder::last_days_to_remind;
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::left_unread::LeftUnread;
use crate::notice_destinations::destinations;
use crate::notices::first_run_today;
use crate::{CommandFailed, StoreError};

/// The run's name in `daily_runs`.
pub(crate) const RUN: &str = Task::HoldReminders.as_str();

/// Whether the hold `h` of the Item `x.item_id` still waits as the reminder `n` tells it:
/// for the same patron, at the same branch, with the same last day (item 8).
pub(crate) const STILL_WAITS: &str = "h.item_id = x.item_id AND h.found = 'W'
     AND h.patron_id = n.patron_id AND h.pickup_id = n.branch_id AND h.expires_on = n.hold_until";

/// Whether the reminder has a hold that still waits as it tells.
pub(crate) fn still_true(connection: &Connection, notice: i64) -> rusqlite::Result<bool> {
    // Only the constant above goes into the text; every value is bound.
    connection
        .prepare_cached(&format!(
            "SELECT EXISTS (SELECT 1 FROM notices n JOIN notice_items x ON x.notice_id = n.id
                                              JOIN holds h ON {STILL_WAITS}
                             WHERE n.id = ?1)"
        ))?
        .query_row([notice], |row| row.get(0))
}

/// Takes away the reminders not yet sent that no hold waits for any more, or whose last day
/// is before `today` (item 8).
fn drop_stale(connection: &Connection, today: Date) -> rusqlite::Result<usize> {
    let pending = connection
        .prepare_cached(
            "SELECT id, hold_until < ?2 FROM notices WHERE status = 'pending' AND kind = ?1",
        )?
        .query_map(
            params![NoticeTextKind::HoldReminder.as_str(), today.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .collect::<rusqlite::Result<Vec<(i64, bool)>>>()?;
    let mut dropped = 0;
    for (notice, past) in pending {
        if past || !still_true(connection, notice)? {
            connection.execute("DELETE FROM notice_items WHERE notice_id = ?1", [notice])?;
            dropped += connection.execute("DELETE FROM notices WHERE id = ?1", [notice])?;
        }
    }
    Ok(dropped)
}

/// One reminder: whose holds, where they wait and until when (item 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    patron: PatronId,
    branch: i64,
    until: Date,
}

/// The holds of a reminder, and how the patron wants it.
#[derive(Debug, Default)]
struct Waiting {
    items: Vec<i64>,
    wanted: Option<Transports>,
}

/// The holds waiting whose last day is from `first` to `last`, by reminder.
fn waiting(
    connection: &Connection,
    (first, last): (Date, Date),
    left: &mut LeftUnread,
) -> rusqlite::Result<BTreeMap<Key, Waiting>> {
    let mut statement = connection.prepare_cached(
        "SELECT h.patron_id, h.pickup_id, h.expires_on, h.item_id, d.email, d.sms, h.id
         FROM holds h
         LEFT JOIN due_notice_preferences d
             ON d.patron_id = h.patron_id AND d.kind = 'HOLD_REMINDER'
         WHERE h.found = 'W' AND h.expires_on BETWEEN ?1 AND ?2 AND h.item_id IS NOT NULL
         ORDER BY h.id",
    )?;
    let mut rows = statement.query(params![first.to_string(), last.to_string()])?;
    let mut found: BTreeMap<Key, Waiting> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let until = row.get::<_, String>(2)?.parse().map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(2, Type::Text, Box::new(error))
        });
        let Some(until) = left.skip(Unread::Hold(row.get(6)?), until)? else {
            continue;
        };
        let key = Key {
            patron: PatronId(row.get(0)?),
            branch: row.get(1)?,
            until,
        };
        let wanted: (Option<bool>, Option<bool>) = (row.get(4)?, row.get(5)?);
        let of = found.entry(key).or_default();
        of.items.push(row.get(3)?);
        if let (Some(email), Some(sms)) = wanted {
            of.wanted = Some(Transports { email, sms });
        }
    }
    Ok(found)
}

/// Queues the reminder by each transport the patron wants, one printed in place of those
/// that cannot reach them (item 6); how many notices.
///
/// Koha: `Koha::Patron::queue_notice`.
fn remind(
    connection: &Connection,
    key: Key,
    waiting: &Waiting,
    at: &Zoned,
) -> rusqlite::Result<usize> {
    let Some(by) = waiting.wanted else {
        return Ok(0);
    };
    let known = destinations(connection, key.patron, by)?;
    let to = |way: Transport| {
        known
            .iter()
            .find(|(transport, _)| *transport == way)
            .and_then(|(_, to)| to.as_deref())
    };
    let reach = Reach {
        email: to(Transport::Email).is_some(),
        mobile: to(Transport::Mobile).is_some(),
        channel: true,
    };
    let ways = ways(waiting.wanted, false, reach);
    for &way in &ways {
        connection.execute(
            "INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, day,
                                  created_at, hold_until)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                key.patron.0,
                NoticeTextKind::HoldReminder.as_str(),
                key.branch,
                way.as_str(),
                to(way),
                at.date().to_string(),
                at.to_string(),
                key.until.to_string()
            ],
        )?;
        let id = connection.last_insert_rowid();
        for item in &waiting.items {
            connection.execute(
                "INSERT INTO notice_items (notice_id, item_id, due) VALUES (?1, ?2, NULL)",
                params![id, item],
            )?;
        }
    }
    Ok(ways.len())
}

fn queue(
    connection: &Connection,
    at: &Zoned,
    days: u32,
    left: &mut LeftUnread,
) -> rusqlite::Result<usize> {
    let today = at.date();
    if days == 0 {
        // Turned on again, the choice reminds of the day only.
        connection.execute("DELETE FROM daily_runs WHERE name = ?1", [RUN])?;
        return Ok(0);
    }
    let last_run: Option<String> = connection
        .query_row("SELECT day FROM daily_runs WHERE name = ?1", [RUN], |row| {
            row.get(0)
        })
        .optional()?;
    if !first_run_today(connection, RUN, today)? {
        return Ok(0);
    }
    // A day the store wrote is always readable; anything else counts as no run.
    let last_run = last_run.and_then(|day| day.parse().ok());
    let Some(days) = last_days_to_remind(today, last_run, days) else {
        return Ok(0);
    };
    let mut queued = 0;
    for (key, holds) in waiting(connection, days, left)? {
        queued += remind(connection, key, &holds, at)?;
    }
    Ok(queued)
}

/// Applies `circ.queue_hold_reminders`: takes away the reminders no hold waits for any more,
/// on every run, and once a day queues those of the holds whose last day is as far as the
/// library chose.
///
/// Koha: `misc/cronjobs/holds/holds_reminder.pl -c`.
pub(crate) fn queue_hold_reminders(
    connection: &Connection,
    at: &Zoned,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let dropped = drop_stale(connection, at.date()).map_err(StoreError::from)?;
    let days = policy.hold_reminder_days().value;
    let mut left = LeftUnread::default();
    let queued = queue(connection, at, days, &mut left).map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::HoldRemindersQueued {
            queued,
            dropped,
            unread: left.into_vec(),
        },
    ))
}

/// What a run of `today` with the choice at `days` would do; `None` when it would look at
/// no day (item 10).
pub(crate) fn impact(
    connection: &Connection,
    today: Date,
    days: u32,
) -> rusqlite::Result<Option<Impact>> {
    let Some((_, day)) = last_days_to_remind(today, None, days) else {
        return Ok(None);
    };
    let found = waiting(connection, (day, day), &mut LeftUnread::default())?;
    let patrons: BTreeSet<PatronId> = found.keys().map(|key| key.patron).collect();
    let told: BTreeSet<PatronId> = found
        .iter()
        .filter(|(_, waiting)| waiting.wanted.is_some_and(Transports::any))
        .map(|(key, _)| key.patron)
        .collect();
    let count = |many: usize| u64::try_from(many).unwrap_or(u64::MAX);
    Ok(Some(Impact::HoldsToRemind {
        day,
        holds: count(found.values().map(|waiting| waiting.items.len()).sum()),
        patrons: count(patrons.len()),
        told: count(told.len()),
    }))
}
