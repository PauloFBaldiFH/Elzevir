// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice center: the patrons' notices by state and channel, why one failed, sending
//! one again, and the daily runs (docs/specs/circulation/notices.md, items 41 to 50).

use std::sync::LazyLock;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::notice_center::{
    DailyRun, FailedBecause, NoticeAsk, NoticeLine, NoticeState, NoticesPage, ResendRefusal,
    RunName,
};
use elzevir_app::notices::{NoticeId, NoticeOutcome};
use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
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

pub(crate) fn transport_at(row: &Row<'_>, column: usize) -> rusqlite::Result<Transport> {
    let name: String = row.get(column)?;
    Transport::from_name(&name).ok_or_else(|| unreadable(column, "no such transport"))
}

/// One page of the notices `ask` wants, of the patrons of the branches in `sight`
/// (`patron_sight::branches`), with the count of each state.
pub(crate) fn center(
    connection: &Connection,
    sight: Option<&str>,
    ask: &NoticeAsk,
) -> rusqlite::Result<NoticesPage> {
    let from = if ask.patron.is_some() {
        OF_PATRON
    } else {
        OF_EVERYONE
    };
    let patron = ask.patron.map(|patron| patron.0);
    let channel = ask.channel.map(Transport::as_str);
    Ok(NoticesPage {
        counts: counts(connection, from, (patron, channel, sight))?,
        lines: lines(connection, from, (patron, channel, sight), ask)?,
    })
}

fn counts(
    connection: &Connection,
    from: &'static str,
    (patron, channel, sight): (Option<i64>, Option<&str>, Option<&str>),
) -> rusqlite::Result<[usize; NoticeState::ALL.len()]> {
    let mut counts = [0; NoticeState::ALL.len()];
    let state = &*STATE;
    // Only the constants above go into the text; every value is bound.
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {state} AS state, n.transport, count(*) {from}
           AND (?2 IS NULL OR n.transport = ?2)
           AND (?3 IS NULL OR n.patron_id IN (SELECT id FROM patrons WHERE branch_id IN
                    (SELECT value FROM json_each(?3))))
         GROUP BY state, n.transport"
    ))?;
    let mut rows = statement.query(params![patron, channel, sight])?;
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

/// The status of the notice `n`, or `settled` for one that waits when what it tells is over.
static STATE: LazyLock<String> = LazyLock::new(|| {
    format!(
        "(CASE WHEN n.status = 'pending' AND NOT {} THEN 'settled' ELSE n.status END)",
        *crate::notices::STILL_TRUE
    )
});

/// The status of a state, and whether it is of paper; `None` for either.
const fn stored(state: NoticeState) -> (&'static str, Option<bool>) {
    match state {
        NoticeState::ToSend => ("pending", Some(false)),
        NoticeState::ToPrint => ("pending", Some(true)),
        NoticeState::Sent => ("sent", None),
        NoticeState::Failed => ("failed", None),
        NoticeState::Settled => ("settled", None),
    }
}

fn lines(
    connection: &Connection,
    from: &'static str,
    (patron, channel, sight): (Option<i64>, Option<&str>, Option<&str>),
    ask: &NoticeAsk,
) -> rusqlite::Result<Vec<NoticeLine>> {
    let (status, paper) = ask.state.map(stored).unzip();
    let limit = i64::try_from(ask.per_page).unwrap_or(i64::MAX);
    let offset = i64::try_from(ask.page.saturating_sub(1))
        .unwrap_or(i64::MAX)
        .saturating_mul(limit);
    let state = &*STATE;
    let mut statement = connection.prepare_cached(&format!(
        "SELECT x.id, x.patron_id, p.surname, coalesce(p.preferred_name, p.first_name), x.kind, x.level, b.name,
                x.transport, x.day, x.state, x.sent_at, x.to_address, x.guarantors
         FROM (SELECT n.*, {state} AS state {from}
                 AND (?2 IS NULL OR n.transport = ?2)
                 AND (?3 IS NULL OR {state} = ?3)
                 AND (?4 IS NULL OR (n.transport = 'print') = ?4)
                 AND (?7 IS NULL OR n.patron_id IN (SELECT id FROM patrons WHERE branch_id IN
                          (SELECT value FROM json_each(?7))))
               ORDER BY n.id DESC LIMIT ?5 OFFSET ?6) x
         JOIN patrons p ON p.id = x.patron_id
         JOIN branches b ON b.id = x.branch_id
         ORDER BY x.id DESC"
    ))?;
    let found = statement
        .query_map(
            params![
                patron,
                channel,
                status,
                paper.flatten(),
                limit,
                offset,
                sight
            ],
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

/// The notices `ask` wants that failed since `since` for what may be the library's own fault and
/// still tell something true, the oldest first (notices.md, item 45a).
pub(crate) fn failed_by_the_library(
    connection: &Connection,
    sight: Option<&str>,
    ask: &NoticeAsk,
    since: Date,
) -> rusqlite::Result<Vec<NoticeId>> {
    let from = if ask.patron.is_some() {
        OF_PATRON
    } else {
        OF_EVERYONE
    };
    let still_true = &*crate::notices::STILL_TRUE;
    // Only the constants go into the text; every value is bound.
    let mut statement = connection.prepare_cached(&format!(
        "SELECT n.id, n.patron_id {from}
           AND n.status = 'failed' AND n.to_address IS NOT NULL
           AND substr(n.sent_at, 1, 10) >= ?2
           AND (?3 IS NULL OR n.transport = ?3)
           AND (?4 IS NULL OR n.patron_id IN (SELECT id FROM patrons WHERE branch_id IN
                    (SELECT value FROM json_each(?4))))
           AND {still_true}
         ORDER BY n.id"
    ))?;
    let mut rows = statement.query(params![
        ask.patron.map(|patron| patron.0),
        since.to_string(),
        ask.channel.map(Transport::as_str),
        sight
    ])?;
    let mut failed = Vec::new();
    while let Some(row) = rows.next()? {
        if failed.len() == ask.per_page {
            break;
        }
        let (notice, patron) = (NoticeId(row.get(0)?), PatronId(row.get(1)?));
        if matches!(
            said(connection, patron, notice)?,
            FailedBecause::Said(why) if why.is_about_the_library()
        ) && !crate::hold_cancellation_notice::forgotten(connection, notice)?
        {
            failed.push(notice);
        }
    }
    Ok(failed)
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
        guarantors: row.get(12)?,
    })
}

/// Why the sender says `notice` failed, from the last time it was marked: the command is
/// logged with the patron as one of its entities, so only theirs are read.
pub(crate) fn said(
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

/// How many times the staff sent `notice` again: as in [`said`], only the entries of its
/// patron are read.
pub(crate) fn times_sent_again(connection: &Connection, notice: NoticeId) -> rusqlite::Result<u64> {
    let times: u32 = connection
        .prepare_cached(
            "SELECT count(*)
             FROM notices n
             JOIN audit_entities e ON e.entity_kind = ?1 AND e.entity_id = n.patron_id
             JOIN audit_log l ON l.seq = e.audit_seq
             WHERE n.id = ?2 AND l.kind = 'circ.resend_notice'
               AND json_extract(l.command, '$.Circulation.ResendNotice.notice') = n.id",
        )?
        .query_row(params![AuditEntity::Patron.number(), notice.0], |row| {
            row.get(0)
        })?;
    Ok(times.into())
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
    if !crate::notices::still_true(connection, notice).map_err(storage)? {
        return refused(ResendRefusal::NoLongerWaiting);
    }
    let by = Transports {
        email: channel == Transport::Email,
        sms: channel == Transport::Mobile,
    };
    let to = if kind.is_some_and(NoticeTextKind::to_library) {
        let to = match kind {
            Some(NoticeTextKind::Request(_)) => {
                crate::interlibrary::address_again(connection, notice.0)
            }
            _ => crate::hold_placed_notices::branch_address(connection, notice.0),
        };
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
            "UPDATE notices SET status = 'pending', sent_at = NULL, to_address = ?2, guarantors = 0
             WHERE id = ?1",
            params![notice.0, to],
        )
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeResent {
        patron,
    }))
}

/// When each daily run last went through, and the notices it queued that day.
pub(crate) fn runs(connection: &Connection) -> rusqlite::Result<Vec<DailyRun>> {
    RunName::ALL
        .into_iter()
        .map(|name| {
            let day = crate::task_runs::last_day(connection, name.task())?;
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
