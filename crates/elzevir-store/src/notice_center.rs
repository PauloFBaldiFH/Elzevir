// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice center: the patrons' notices by state and channel, why one failed, sending
//! one again, and the daily runs (docs/specs/circulation/notices.md, items 41 to 50).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::notice_center::{
    DailyRun, FailedBecause, NoticeAsk, NoticeLine, NoticeState, NoticesPage, ResendRefusal,
    RunName, day_of,
};
use elzevir_app::notices::{NoticeId, NoticeOutcome};
use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::notice_destinations::destinations;
use crate::{CommandFailed, StoreError};

/// The notices the center has, one arm per way to reach them: a patron's own come by
/// `notices_by_patron`, and an anonymized patron's never.
const OF_EVERYONE: &str = "FROM notices n
     WHERE ?1 IS NULL
       AND n.patron_id NOT IN (SELECT id FROM patrons WHERE anonymized_at IS NOT NULL)";
const OF_PATRON: &str = "FROM notices n
     WHERE n.patron_id = ?1
       AND EXISTS (SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL)";

/// A value the store never writes.
fn unreadable(column: usize, what: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, what.into())
}

fn transport_at(row: &Row<'_>, column: usize) -> rusqlite::Result<Transport> {
    let name: String = row.get(column)?;
    Transport::from_name(&name).ok_or_else(|| unreadable(column, "no such transport"))
}

/// One page of the notices `ask` wants, with the count of each state.
pub(crate) fn center(connection: &Connection, ask: &NoticeAsk) -> rusqlite::Result<NoticesPage> {
    let from = if ask.patron.is_some() {
        OF_PATRON
    } else {
        OF_EVERYONE
    };
    let patron = ask.patron.map(|patron| patron.0);
    let channel = ask.channel.map(Transport::as_str);
    Ok(NoticesPage {
        counts: counts(connection, from, (patron, channel))?,
        lines: lines(connection, from, (patron, channel), ask)?,
    })
}

fn counts(
    connection: &Connection,
    from: &'static str,
    (patron, channel): (Option<i64>, Option<&str>),
) -> rusqlite::Result<[usize; 4]> {
    let mut counts = [0; 4];
    // Only the constants above go into the text; every value is bound.
    let mut statement = connection.prepare_cached(&format!(
        "SELECT n.status, n.transport, count(*) {from}
           AND (?2 IS NULL OR n.transport = ?2)
         GROUP BY n.status, n.transport"
    ))?;
    let mut rows = statement.query(params![patron, channel])?;
    while let Some(row) = rows.next()? {
        let status: String = row.get(0)?;
        let state = NoticeState::of(&status, transport_at(row, 1)?)
            .ok_or_else(|| unreadable(0, "no such status"))?;
        let found: i64 = row.get(2)?;
        for (of, count) in NoticeState::ALL.iter().zip(&mut counts) {
            if *of == state {
                *count += usize::try_from(found).unwrap_or(0);
            }
        }
    }
    Ok(counts)
}

/// The stored status of a state, and whether it is of paper; `None` for either.
const fn stored(state: NoticeState) -> (&'static str, Option<bool>) {
    match state {
        NoticeState::ToSend => ("pending", Some(false)),
        NoticeState::ToPrint => ("pending", Some(true)),
        NoticeState::Sent => ("sent", None),
        NoticeState::Failed => ("failed", None),
    }
}

fn lines(
    connection: &Connection,
    from: &'static str,
    (patron, channel): (Option<i64>, Option<&str>),
    ask: &NoticeAsk,
) -> rusqlite::Result<Vec<NoticeLine>> {
    let (status, paper) = ask.state.map(stored).unzip();
    let limit = i64::try_from(ask.per_page).unwrap_or(i64::MAX);
    let offset = i64::try_from(ask.page.saturating_sub(1))
        .unwrap_or(i64::MAX)
        .saturating_mul(limit);
    let mut statement = connection.prepare_cached(&format!(
        "SELECT x.id, x.patron_id, p.surname, coalesce(p.preferred_name, p.first_name), x.kind, x.level, b.name,
                x.transport, x.day, x.status, x.sent_at, x.to_address
         FROM (SELECT n.* {from}
                 AND (?2 IS NULL OR n.transport = ?2)
                 AND (?3 IS NULL OR n.status = ?3)
                 AND (?4 IS NULL OR (n.transport = 'print') = ?4)
               ORDER BY n.id DESC LIMIT ?5 OFFSET ?6) x
         JOIN patrons p ON p.id = x.patron_id
         JOIN branches b ON b.id = x.branch_id
         ORDER BY x.id DESC"
    ))?;
    let found = statement
        .query_map(
            params![patron, channel, status, paper.flatten(), limit, offset],
            line,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    found
        .into_iter()
        .map(|mut line| {
            if line.state == NoticeState::Failed {
                line.because = Some(if line.to.is_none() {
                    FailedBecause::NoAddress
                } else {
                    said(connection, line.patron, line.id)?
                });
            } else {
                line.to = None;
            }
            Ok(line)
        })
        .collect()
}

fn line(row: &Row<'_>) -> rusqlite::Result<NoticeLine> {
    let kind: String = row.get(4)?;
    let level: Option<i64> = row.get(5)?;
    let named = level.map_or_else(|| kind.clone(), |level| format!("{kind}{level}"));
    let channel = transport_at(row, 7)?;
    let day: String = row.get(8)?;
    let status: String = row.get(9)?;
    let done: Option<String> = row.get(10)?;
    Ok(NoticeLine {
        id: NoticeId(row.get(0)?),
        patron: PatronId(row.get(1)?),
        surname: row.get(2)?,
        first_name: row.get(3)?,
        kind: NoticeTextKind::from_name(&named)
            .ok_or_else(|| unreadable(4, "no such kind of notice"))?,
        branch: row.get(6)?,
        channel,
        day: day.parse().map_err(|_| unreadable(8, "not a day"))?,
        state: NoticeState::of(&status, channel).ok_or_else(|| unreadable(9, "no such status"))?,
        // Written in the library's time zone, as every time a command brings.
        done: done
            .as_deref()
            .and_then(|at| at.get(..10))
            .and_then(|day| day.parse().ok()),
        because: None,
        to: row.get(11)?,
    })
}

/// Why the sender says `notice` failed, from the last time it was marked: the command is
/// logged with the patron as one of its entities, so only theirs are read.
fn said(
    connection: &Connection,
    patron: PatronId,
    notice: NoticeId,
) -> rusqlite::Result<FailedBecause> {
    let command: Option<String> = connection
        .prepare_cached(
            "SELECT l.command
             FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND l.kind = 'circ.mark_notice'
               AND json_extract(l.command, '$.Circulation.MarkNotice.notice') = ?3
             ORDER BY e.audit_seq DESC LIMIT 1",
        )?
        .query_row(
            params![AuditEntity::Patron.number(), patron.0, notice.0],
            |row| row.get(0),
        )
        .optional()?;
    let outcome = command.and_then(|command| {
        // An entry this build cannot read has no reason to show.
        match serde_json::from_str(&command).ok()? {
            WriteCommand::Circulation(CirculationCommand::MarkNotice { outcome, .. }) => {
                Some(outcome)
            }
            _ => None,
        }
    });
    Ok(match outcome {
        Some(NoticeOutcome::NotDelivered(failure)) => FailedBecause::Said(failure),
        _ => FailedBecause::NotRecorded,
    })
}

/// Applies `circ.resend_notice`: a sent or failed notice waits again, to the patron's
/// address or number of now.
///
/// Koha: `C4::Letters::ResendMessage`.
pub(crate) fn resend(
    connection: &Connection,
    notice: NoticeId,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let refused = |refusal: ResendRefusal| {
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            refusal.into(),
        )))
    };
    let found = connection
        .query_row(
            "SELECT n.patron_id, n.transport, n.status = 'pending', n.kind
             FROM notices n JOIN patrons p ON p.id = n.patron_id
             WHERE n.id = ?1 AND p.anonymized_at IS NULL",
            [notice.0],
            |row| {
                Ok((
                    PatronId(row.get(0)?),
                    transport_at(row, 1)?,
                    row.get::<_, bool>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((patron, channel, waits, kind)) = found else {
        return refused(ResendRefusal::Gone);
    };
    if waits {
        return refused(ResendRefusal::StillPending);
    }
    if crate::hold_cancellation_notice::forgotten(connection, notice).map_err(storage)? {
        return refused(ResendRefusal::Forgotten);
    }
    let kind = NoticeTextKind::from_name(&kind);
    if kind == Some(NoticeTextKind::HoldReminder)
        && !crate::hold_reminders::still_true(connection, notice.0).map_err(storage)?
    {
        return refused(ResendRefusal::NoLongerWaiting);
    }
    let by = Transports {
        email: channel == Transport::Email,
        sms: channel == Transport::Mobile,
    };
    let to = if kind == Some(NoticeTextKind::HoldPlacedToLibrary) {
        let to = crate::hold_placed_notices::branch_address(connection, notice.0);
        let Some(to) = to.map_err(storage)? else {
            return refused(ResendRefusal::NoBranchAddress);
        };
        Some(to)
    } else {
        destinations(connection, patron, by)
            .map_err(storage)?
            .into_iter()
            .find_map(|(_, to)| to)
    };
    if to.is_none() && channel != Transport::Print {
        return refused(ResendRefusal::NoAddress { patron, channel });
    }
    connection
        .execute(
            "UPDATE notices SET status = 'pending', sent_at = NULL, to_address = ?2
             WHERE id = ?1",
            params![notice.0, to],
        )
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeResent {
        patron,
    }))
}

/// When each daily run last went through, and the notices it queued that day.
pub(crate) fn runs(connection: &Connection, zone: &TimeZone) -> rusqlite::Result<Vec<DailyRun>> {
    RunName::ALL
        .into_iter()
        .map(|name| {
            let day = match name {
                RunName::OverdueNotices => once_a_day(connection, "overdue_notices")?,
                RunName::DueNotices => once_a_day(connection, "due_notices")?,
                RunName::AutoRenewals => once_a_day(connection, "auto_renewals")?,
                RunName::ExpiryNotices => once_a_day(connection, crate::expiry_notices::RUN)?,
                RunName::HoldReminders => once_a_day(connection, crate::hold_reminders::RUN)?,
                RunName::Fines => logged(connection, "circ.charge_overdues", zone)?,
                RunName::ExpiredHolds => logged(connection, "circ.expire_holds", zone)?,
            };
            let kinds: &[&str] = match name {
                RunName::OverdueNotices => &["OVERDUE"],
                RunName::DueNotices => &["ADVANCE", "DUE"],
                RunName::AutoRenewals => &["RENEWAL"],
                RunName::ExpiryNotices => &["MEMBERSHIP_EXPIRY"],
                RunName::HoldReminders => &["HOLD_REMINDER"],
                RunName::Fines | RunName::ExpiredHolds => &[],
            };
            let queued = match day {
                Some(day) if !kinds.is_empty() => Some(queued_on(connection, day, kinds)?),
                _ => None,
            };
            Ok(DailyRun { name, day, queued })
        })
        .collect()
}

/// The last day the run called `name` went through (`notices.rs`, `first_run_today`).
fn once_a_day(connection: &Connection, name: &str) -> rusqlite::Result<Option<Date>> {
    let day: Option<String> = connection
        .prepare_cached("SELECT day FROM daily_runs WHERE name = ?1")?
        .query_row([name], |row| row.get(0))
        .optional()?;
    Ok(day.and_then(|day| day.parse().ok()))
}

/// The day of the last logged command of `kind`, for a run that goes every hour.
fn logged(connection: &Connection, kind: &str, zone: &TimeZone) -> rusqlite::Result<Option<Date>> {
    let at: Option<String> = connection
        .prepare_cached("SELECT max(at) FROM audit_log WHERE kind = ?1")?
        .query_row([kind], |row| row.get(0))?;
    Ok(at.and_then(|at| day_of(&at, zone)))
}

/// The notices of `kinds` queued on `day`. Notices are numbered as they are queued, so it
/// reads from the newest and stops at the first one of an earlier day.
fn queued_on(connection: &Connection, day: Date, kinds: &[&str]) -> rusqlite::Result<usize> {
    let day = day.to_string();
    let mut statement =
        connection.prepare_cached("SELECT day, kind FROM notices ORDER BY id DESC")?;
    let mut rows = statement.query([])?;
    let mut queued = 0;
    while let Some(row) = rows.next()? {
        let of: String = row.get(0)?;
        if of < day {
            break;
        }
        let kind: String = row.get(1)?;
        if of == day && kinds.contains(&kind.as_str()) {
            queued += 1;
        }
    }
    Ok(queued)
}
