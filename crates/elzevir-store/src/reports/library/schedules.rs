// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports on a schedule (docs/specs/operations/reports.md, "Reports on a schedule"): the
//! schedules, the claim of a day before its run, and how the run ended.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::reports::ReportError;
use elzevir_app::reports::delivery::{DestinationId, Recipients};
use elzevir_app::reports::institution::ReportRefusal;
use elzevir_app::reports::kept::ResultId;
use elzevir_app::reports::schedule::{
    ChangeSchedule, Days, Ended, LastRun, ListedSchedule, MOST_RESULTS, MOST_SCHEDULES,
    MOST_STOPPED, MonthDay, NoteSchedule, Plan, ReportSchedules, Schedule, ScheduleChange,
    ScheduleId, ScheduleRun, Stopped, Weekdays, When,
};
use elzevir_app::reports::studio::PreviewError;
use elzevir_app::staff::StaffId;
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{deliveries, kept, of_institution, sharing};
use crate::reports::run::{Granted, granted};
use crate::reports::{count, failed};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

const fn refused() -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::ReportRevision)
}

/// Makes a change for the account that asks it.
pub(crate) fn change(
    tx: &WriteTx<'_>,
    by: StaffId,
    changed: &ChangeSchedule,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    let ChangeSchedule {
        report_id: report,
        change,
        at,
    } = changed;
    // A schedule runs as its account, so only one that runs the report makes or sets it.
    if tx.actor() != Some(by.0) || !kept::runs(db, by, *report).map_err(StoreError::from)? {
        return Err(refused());
    }
    let may_mind = minds(db, by, *report).map_err(StoreError::from)?;
    let since = at.to_string();
    let done = match change {
        ScheduleChange::Make(plan) => {
            let made: i64 = db
                .query_row(
                    "SELECT count(*) FROM report_schedules WHERE report_id = ?1",
                    [report],
                    |row| row.get(0),
                )
                .map_err(StoreError::from)?;
            if count(made) >= MOST_SCHEDULES as u64 {
                let most = MOST_SCHEDULES;
                return Err(CommandFailed::Rejected(
                    ReportRefusal::ManySchedules { most }.into(),
                ));
            }
            let (weekdays, month_day) = days(plan.when.days);
            db.execute(
                "INSERT INTO report_schedules
                     (report_id, staff_id, name, weekdays, month_day, at, answers, since)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    report,
                    by.0,
                    plan.name,
                    weekdays,
                    month_day,
                    plan.when.at.to_string(),
                    answers(plan)?,
                    since
                ],
            )
        }
        ScheduleChange::Set(id, plan, read) => {
            as_read(db, (*id, *report, by), read.as_ref())?;
            let (weekdays, month_day) = days(plan.when.days);
            db.execute(
                "UPDATE report_schedules
                 SET name = ?4, weekdays = ?5, month_day = ?6, at = ?7, answers = ?8, since = ?9,
                     strikes = 0
                 WHERE id = ?1 AND report_id = ?2 AND staff_id = ?3",
                params![
                    id.0,
                    report,
                    by.0,
                    plan.name,
                    weekdays,
                    month_day,
                    plan.when.at.to_string(),
                    answers(plan)?,
                    since
                ],
            )
        }
        ScheduleChange::Resume(id) => db.execute(
            "UPDATE report_schedules SET paused = 0, strikes = 0, since = ?4
             WHERE id = ?1 AND report_id = ?2 AND staff_id = ?3 AND paused",
            params![id.0, report, by.0, since],
        ),
        ScheduleChange::Pause(id) => db.execute(
            "UPDATE report_schedules SET paused = 1
             WHERE id = ?1 AND report_id = ?2 AND (staff_id = ?3 OR ?4) AND NOT paused",
            params![id.0, report, by.0, may_mind],
        ),
        ScheduleChange::Delete(id) => {
            // A refusal below takes this back with the whole transaction.
            deliveries::drop_waiting(db, *id).map_err(StoreError::from)?;
            db.execute(
                "DELETE FROM report_schedules
                 WHERE id = ?1 AND report_id = ?2 AND (staff_id = ?3 OR ?4)",
                params![id.0, report, by.0, may_mind],
            )
        }
    };
    if done.map_err(StoreError::from)? != 1 {
        return Err(refused());
    }
    let named = match change {
        ScheduleChange::Make(plan) => Some((ScheduleId(db.last_insert_rowid()), &plan.to)),
        ScheduleChange::Set(id, plan, _) => Some((*id, &plan.to)),
        _ => None,
    };
    if let Some((schedule, to)) = named
        && !deliveries::name(db, *report, schedule, to).map_err(StoreError::from)?
    {
        return Err(refused());
    }
    Ok(WriteOutput::ReportLibraryChanged)
}

/// Refuses when a schedule of the account is another than what its form had read.
fn as_read(
    db: &Connection,
    (id, report, by): (ScheduleId, i64, StaffId),
    read: Option<&ReadMark>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let now = || {
        let sql = format!("{LISTED} WHERE s.id = ?1 AND s.report_id = ?2 AND s.staff_id = ?3");
        db.query_row(&sql, [id.0, report, by.0], schedule)
            .optional()
            .map(|stored| stored.map(|stored| stored.plan.mark()))
    };
    crate::read_marks::unchanged(read, now, ReportRefusal::Stale)
}

/// Whether the account changes the reports of the institution and this is one of them, so that
/// it sees, pauses, and deletes the schedules others made of it.
pub(super) fn minds(db: &Connection, account: StaffId, report: i64) -> rusqlite::Result<bool> {
    Ok(of_institution(db, report)? && sharing::rights(db, account)?.is_some())
}

/// Notes what the server did of the run of a day.
pub(crate) fn note(
    tx: &WriteTx<'_>,
    note: &NoteSchedule,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    let (id, day) = (note.schedule.0, note.day.to_string());
    let done = match &note.run {
        // The day before the run: whoever writes it first is the only one that runs it.
        ScheduleRun::Claim => db.execute(
            "UPDATE report_schedules SET ran_day = ?2, ran_at = ?3, lines = NULL, stopped = NULL
             WHERE id = ?1 AND NOT paused AND ran_day IS NOT ?2",
            params![id, day, note.at.to_string()],
        ),
        ScheduleRun::Stopped(why) => db.execute(
            "UPDATE report_schedules
             SET stopped = ?3, strikes = strikes + ?4, paused = (paused OR strikes + ?4 >= ?5)
             WHERE id = ?1 AND ran_day = ?2",
            params![id, day, why.code(), why.needs_a_person(), MOST_STOPPED],
        ),
    };
    if done.map_err(StoreError::from)? == 1 {
        Ok(WriteOutput::ReportLibraryChanged)
    } else {
        Err(refused())
    }
}

/// Whether the schedule is still there, of this report and this account.
pub(super) fn is_of(
    db: &Connection,
    schedule: ScheduleId,
    report: i64,
    account: StaffId,
) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM report_schedules
                        WHERE id = ?1 AND report_id = ?2 AND staff_id = ?3)",
        [schedule.0, report, account.0],
        |row| row.get(0),
    )
}

/// Notes that a kept result is of a schedule, which keeps its last ones.
pub(super) fn gave(
    db: &Connection,
    id: i64,
    schedule: ScheduleId,
    lines: usize,
) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO report_scheduled_results (result_id, schedule_id) VALUES (?1, ?2)",
        [id, schedule.0],
    )?;
    db.execute(
        "UPDATE report_schedules SET lines = ?2, strikes = 0 WHERE id = ?1",
        params![schedule.0, i64::try_from(lines).unwrap_or(i64::MAX)],
    )?;
    db.execute(
        "DELETE FROM report_results WHERE id IN (
             SELECT result_id FROM report_scheduled_results WHERE schedule_id = ?1
             ORDER BY result_id DESC LIMIT -1 OFFSET ?2)",
        params![schedule.0, i64::try_from(MOST_RESULTS).unwrap_or(i64::MAX)],
    )?;
    deliveries::begin(db, id, schedule, lines)
}

const fn days(days: Days) -> (Option<u8>, Option<i8>) {
    match days {
        Days::OfWeek(days) => (Some(days.bits()), None),
        Days::OfMonth(day) => (None, Some(day.number())),
    }
}

fn answers(plan: &Plan) -> Result<String, StoreError> {
    serde_json::to_string(&plan.typed)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)).into())
}

const LISTED: &str = "SELECT s.id, s.report_id, s.staff_id, a.login, s.name, s.weekdays,
                             s.month_day, s.at, s.answers, s.since, s.paused, s.ran_day, s.ran_at,
                             s.lines, s.stopped,
                             (SELECT max(result_id) FROM report_scheduled_results
                              WHERE schedule_id = s.id),
                             (SELECT json_group_array(staff_id) FROM report_recipients
                              WHERE schedule_id = s.id AND staff_id IS NOT NULL),
                             (SELECT json_group_array(destination_id) FROM report_recipients
                              WHERE schedule_id = s.id AND destination_id IS NOT NULL),
                             EXISTS (SELECT 1 FROM report_sent_empty WHERE schedule_id = s.id)
                      FROM report_schedules s JOIN staff_accounts a ON a.id = s.staff_id";

fn wrong(column: usize, what: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, what.into())
}

/// A stored text as what it says.
fn read<T: std::str::FromStr>(row: &Row<'_>, column: usize) -> rusqlite::Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    let text: String = row.get(column)?;
    text.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}

/// The numbers of a list the database made.
fn numbers(row: &Row<'_>, column: usize) -> rusqlite::Result<Vec<i64>> {
    let list: String = row.get(column)?;
    serde_json::from_str(&list).map_err(|error| wrong(column, &error.to_string()))
}

fn schedule(row: &Row<'_>) -> rusqlite::Result<Schedule> {
    let weekdays = row.get::<_, Option<u8>>(5)?.and_then(Weekdays::from_bits);
    let month_day = row.get::<_, Option<i8>>(6)?.and_then(MonthDay::new);
    let days = (weekdays.map(Days::OfWeek))
        .or(month_day.map(Days::OfMonth))
        .ok_or_else(|| wrong(5, "no day"))?;
    let typed: String = row.get(8)?;
    let plan = Plan {
        name: row.get(4)?,
        when: When {
            days,
            at: read(row, 7)?,
        },
        typed: serde_json::from_str(&typed)
            .map_err(|error| wrong(8, &format!("answers that are not a list: {error}")))?,
        to: Recipients {
            accounts: numbers(row, 16)?.into_iter().map(StaffId).collect(),
            destinations: numbers(row, 17)?.into_iter().map(DestinationId).collect(),
            empty: row.get(18)?,
        },
    };
    let last = if row.get::<_, Option<String>>(11)?.is_some() {
        let stopped: Option<String> = row.get(14)?;
        let ended = match (stopped, row.get::<_, Option<i64>>(13)?) {
            (Some(why), _) => {
                Ended::Stopped(Stopped::of_code(&why).ok_or_else(|| wrong(14, "no such reason"))?)
            }
            (None, Some(lines)) => Ended::Kept {
                result: row.get::<_, Option<i64>>(15)?.map(ResultId),
                lines: Some(count(lines)),
            },
            (None, None) => Ended::Unfinished,
        };
        Some(LastRun {
            day: read(row, 11)?,
            at: read::<Timestamp>(row, 12)?,
            ended,
        })
    } else {
        None
    };
    Ok(Schedule {
        id: ScheduleId(row.get(0)?),
        report_id: row.get(1)?,
        account: StaffId(row.get(2)?),
        login: row.get(3)?,
        plan,
        since: read(row, 9)?,
        paused: row.get(10)?,
        last,
    })
}

/// The schedule as an account may see it: how many lines its last run gave is told only to
/// whom the result opens for.
fn seen(db: &Connection, granted: Option<&Granted>, mut schedule: Schedule) -> Schedule {
    if let Some(LastRun {
        ended: Ended::Kept { result, lines },
        ..
    }) = &mut schedule.last
    {
        let opens = |granted| result.is_some_and(|result| kept::opens(db, result, granted));
        if !granted.is_some_and(opens) {
            *lines = None;
        }
    }
    schedule
}

impl ReportSchedules for ElzevirStore {
    fn schedules(&self, operator: StaffId, report: i64) -> Result<Vec<Schedule>, ReportError> {
        self.readers()
            .read(|db| {
                if !kept::runs(db, operator, report)? {
                    return Ok::<_, rusqlite::Error>(Vec::new());
                }
                let all = minds(db, operator, report)?;
                let mut listed = db.prepare_cached(&format!(
                    "{LISTED} WHERE s.report_id = ?1 AND (s.staff_id = ?2 OR ?3)
                     ORDER BY s.name COLLATE NOCASE, s.id"
                ))?;
                let every = listed
                    .query_map(params![report, operator.0, all], schedule)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                // An account that is granted nothing still sees the schedules, without the lines.
                let granted = granted(db, operator, false).ok();
                let seen = |schedule| seen(db, granted.as_ref(), schedule);
                Ok(every.into_iter().map(seen).collect())
            })
            .map_err(failed)
    }

    fn change_schedule(
        &self,
        by: StaffId,
        report: i64,
        change: ScheduleChange,
        at: Timestamp,
    ) -> Result<(), PreviewError> {
        let changed = ChangeSchedule {
            report_id: report,
            change,
            at,
        };
        let command = WriteCommand::ChangeReportSchedule(by, changed);
        self.change_reports(by, command).map(|_| ())
    }

    fn every_schedule(&self, operator: StaffId) -> Result<Vec<ListedSchedule>, ReportError> {
        self.readers()
            .read(|db| {
                let mut listed = db.prepare_cached(&format!(
                    "{LISTED} ORDER BY a.login COLLATE NOCASE, s.name COLLATE NOCASE, s.id"
                ))?;
                let every = listed
                    .query_map([], schedule)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                // An account that is granted nothing still sees the schedules, without the lines.
                let granted = granted(db, operator, false).ok();
                let mut named =
                    db.prepare_cached("SELECT name FROM report_definitions WHERE id = ?1")?;
                (every.into_iter())
                    .map(|schedule| -> rusqlite::Result<_> {
                        let runs = kept::runs(db, operator, schedule.report_id)?;
                        let report = if runs {
                            Some(named.query_row([schedule.report_id], |row| row.get(0))?)
                        } else {
                            None
                        };
                        let granted = granted.as_ref().filter(|_| runs);
                        let schedule = seen(db, granted, schedule);
                        Ok(ListedSchedule { schedule, report })
                    })
                    .collect()
            })
            .map_err(failed)
    }

    fn running_schedules(&self) -> Result<Vec<Schedule>, ReportError> {
        self.readers()
            .read(|db| {
                let mut listed =
                    db.prepare_cached(&format!("{LISTED} WHERE NOT s.paused ORDER BY s.id"))?;
                listed.query_map([], schedule)?.collect()
            })
            .map_err(failed)
    }

    fn note_schedule(&self, note: NoteSchedule) -> Result<bool, ReportError> {
        let noted = self
            .submit(WriteCommand::NoteReportSchedule(note))
            .map_err(failed)?
            .wait();
        match noted {
            Ok(_) => Ok(true),
            Err(CommandFailed::Rejected(_)) => Ok(false),
            Err(error) => Err(failed(error)),
        }
    }
}
