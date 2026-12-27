// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily run that tells patrons their enrolment is about to end, the category that
//! requires it (docs/specs/circulation/expiry-notices.md) and the message to who renewed
//! their own (docs/specs/circulation/self-renewal.md, items 13 and 14).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_app::tasks::Task;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::expiry_notice::{Reach, ends_to_tell, ways};
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::notices::first_run_today;
use crate::patrons::refused;
use crate::{CommandFailed, StoreError};

/// The run's name in `daily_runs`.
pub(crate) const RUN: &str = Task::ExpiryNotices.as_str();

/// The last day of a patron's enrolment, and how a message about it reaches them.
struct Ending {
    patron: i64,
    branch: i64,
    expires: String,
    email: Option<String>,
    mobile: Option<String>,
    /// The category requires the notice.
    required: bool,
    wanted: Option<Transports>,
}

impl Ending {
    /// How the notice goes, and to which address or number.
    fn destinations(&self, channel: bool) -> Vec<(Transport, Option<&str>)> {
        let reach = Reach {
            email: self.email.is_some(),
            mobile: self.mobile.is_some(),
            channel,
        };
        ways(self.wanted, self.required, reach)
            .into_iter()
            .map(|way| {
                let to = match way {
                    Transport::Email => self.email.as_deref(),
                    Transport::Mobile => self.mobile.as_deref(),
                    Transport::Print => None,
                };
                (way, to)
            })
            .collect()
    }
}

/// The columns [`read`] reads, of the patrons that `$which` keeps.
macro_rules! enrolments {
    ($which:literal) => {
        concat!(
            "SELECT p.id, p.branch_id, p.expires, p.email, p.mobile_number, c.tell_enrolment_end,
                    d.email, d.sms, p.second_email
             FROM patrons p
             JOIN patron_categories c ON c.id = p.category_id
             LEFT JOIN due_notice_preferences d
                 ON d.patron_id = p.id AND d.kind = 'MEMBERSHIP_EXPIRY'
             WHERE p.anonymized_at IS NULL AND ",
            $which,
            " ORDER BY p.id"
        )
    };
}

/// The patrons whose enrolment ends from `first` to `last`.
fn ending(connection: &Connection, (first, last): (Date, Date)) -> rusqlite::Result<Vec<Ending>> {
    read(
        connection,
        // A closing ended the enrolment on purpose: nobody is asked to renew it.
        enrolments!(
            "p.expires BETWEEN ?1 AND ?2 AND NOT EXISTS (
                 SELECT 1 FROM patron_discharges c
                 WHERE c.patron_id = p.id AND c.kind = 'closing' AND c.issued_at IS NOT NULL
                   AND c.reversed_at IS NULL)"
        ),
        params![first.to_string(), last.to_string()],
    )
}

fn read(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> rusqlite::Result<Vec<Ending>> {
    let given = |value: Option<String>| {
        value
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let choice = crate::notice_destinations::notice_email(connection)?;
    let mut statement = connection.prepare_cached(sql)?;
    statement
        .query_map(params, |row| {
            let wanted: (Option<bool>, Option<bool>) = (row.get(6)?, row.get(7)?);
            let (first, second): (Option<String>, Option<String>) = (row.get(3)?, row.get(8)?);
            Ok(Ending {
                patron: row.get(0)?,
                branch: row.get(1)?,
                expires: row.get(2)?,
                email: choice.of(
                    connection,
                    PatronId(row.get(0)?),
                    (first.as_deref(), second.as_deref()),
                )?,
                mobile: given(row.get(4)?),
                required: row.get(5)?,
                wanted: match wanted {
                    (Some(email), Some(sms)) => Some(Transports { email, sms }),
                    _ => None,
                },
            })
        })?
        .collect()
}

/// Queues a message of `kind` about `ending` by each way it goes; how many.
fn insert(
    connection: &Connection,
    ending: &Ending,
    kind: NoticeTextKind,
    (channel, at): (bool, &Zoned),
) -> rusqlite::Result<usize> {
    let ways = ending.destinations(channel);
    for (transport, to) in &ways {
        connection.execute(
            "INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, day,
                                  created_at, expires)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                ending.patron,
                kind.as_str(),
                ending.branch,
                transport.as_str(),
                to,
                at.date().to_string(),
                at.to_string(),
                ending.expires
            ],
        )?;
    }
    Ok(ways.len())
}

/// Queues the message that says until when the enrolment `patron` has just renewed goes: by
/// the ways of the notice that it was about to end, and as if their category required it for
/// who chose none (docs/specs/circulation/self-renewal.md, items 13 and 14).
///
/// Koha: `Koha::REST::V1::Patrons::SelfRenewal::submit`, letter `MEMBERSHIP_RENEWED`.
pub(crate) fn queue_renewed(
    connection: &Connection,
    patron: PatronId,
    (channel, at): (bool, &Zoned),
) -> rusqlite::Result<()> {
    for mut renewed in read(connection, enrolments!("p.id = ?1"), [patron.0])? {
        renewed.required = true;
        insert(
            connection,
            &renewed,
            NoticeTextKind::EnrolmentRenewed,
            (channel, at),
        )?;
    }
    Ok(())
}

/// Queues the notices of the day; the number queued.
fn queue(
    connection: &Connection,
    at: &Zoned,
    (days, channel): (u32, bool),
) -> rusqlite::Result<usize> {
    let today = at.date();
    if days == 0 {
        // Turned on again, the choice tells the patrons of the day only (edge case 4).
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
    let Some(ends) = ends_to_tell(today, last_run, days) else {
        return Ok(0);
    };
    let mut queued = 0;
    for ending in ending(connection, ends)? {
        let kind = NoticeTextKind::EnrolmentEnding;
        queued += insert(connection, &ending, kind, (channel, at))?;
    }
    Ok(queued)
}

/// Applies `circ.queue_expiry_notices`, once a day: the notice of each patron whose
/// enrolment ends `days` from today, or from a day no run looked at.
///
/// Koha: `misc/cronjobs/membership_expiry.pl -c`.
pub(crate) fn queue_expiry_notices(
    connection: &Connection,
    at: &Zoned,
    (policy, phone): (&CirculationPolicy, bool),
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let days = policy.membership_expiry_days_notice().value;
    let queued = queue(connection, at, (days, phone)).map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::ExpiryNoticesQueued { queued },
    ))
}

/// What a run of `today` with the choice at `days` would do; `None` when it would look at
/// no day (item 8).
pub(crate) fn impact(
    connection: &Connection,
    today: Date,
    days: u32,
) -> rusqlite::Result<Option<Impact>> {
    let Some((_, day)) = ends_to_tell(today, None, days) else {
        return Ok(None);
    };
    let patrons = ending(connection, (day, day))?;
    let told = patrons
        .iter()
        .filter(|patron| !patron.destinations(true).is_empty())
        .count();
    let count = |patrons: usize| u64::try_from(patrons).unwrap_or(u64::MAX);
    Ok(Some(Impact::PatronsToTell {
        day,
        ending: count(patrons.len()),
        told: count(told),
    }))
}

/// How many patrons the desk warns on `today` that their enrolment is about to end, with
/// the choice at `days` (item 15).
///
/// Koha: `Koha::Patron::is_going_to_expire`.
pub(crate) fn ending_soon(
    connection: &Connection,
    today: Date,
    days: u32,
) -> rusqlite::Result<u64> {
    if days == 0 {
        return Ok(0);
    }
    // Past the last date a calendar holds, every enrolment not ended is within the days.
    let last = today
        .checked_add(jiff::Span::new().days(i64::from(days).min(3_660_000)))
        .unwrap_or(Date::MAX);
    let patrons: i64 = connection.query_row(
        "SELECT count(*) FROM patrons p
         WHERE p.expires BETWEEN ?1 AND ?2 AND p.anonymized_at IS NULL
           AND NOT EXISTS (
                 SELECT 1 FROM patron_discharges c
                 WHERE c.patron_id = p.id AND c.kind = 'closing' AND c.issued_at IS NOT NULL
                   AND c.reversed_at IS NULL)",
        params![today.to_string(), last.to_string()],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(patrons).unwrap_or(0))
}

/// Applies `patrons.set_category_expiry_notice`: whether every patron of the category gets
/// the notice (item 3).
///
/// Koha: `categories.enforce_expiry_notice`, of `admin/categories.pl`.
pub(crate) fn set_category(
    connection: &Connection,
    category: PatronCategoryId,
    always: bool,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE patron_categories SET tell_enrolment_end = ?2, row_version = row_version + 1
             WHERE id = ?1",
            params![category.0, always],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(PatronRefusal::UnknownCategory));
    }
    Ok(PatronOutput::CategoryChanged(Some(category)))
}
