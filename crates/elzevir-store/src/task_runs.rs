// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of the tasks the server runs by itself, on SQLite
//! (docs/specs/operations/tasks.md, items 5 to 16).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::tasks::{
    Cadence, KEPT_DAYS, RUNS_PER_PAGE, RunsAsk, RunsPage, Task, TaskCommand, TaskEnd, TaskHistory,
    TaskOutcome, TaskOutput, TaskPast, TaskReadError, TaskRefusal, TaskRun, TaskRunId,
};
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan as _};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: TaskRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Tasks(refusal))
}

/// Applies a change to the history.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &TaskCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let output = match command {
        TaskCommand::Begin { task, day, at } | TaskCommand::Ask { task, day, at } => {
            if task.cadence() == Cadence::Daily
                && done_on(connection, *task, *day).map_err(StoreError::from)?
            {
                return Err(refused(TaskRefusal::DoneToday));
            }
            interrupt(connection, Some(*task), *at).map_err(StoreError::from)?;
            connection
                .execute(
                    "INSERT INTO task_runs (task, day, started_at, staff_id)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![task.as_str(), day.to_string(), at.to_string(), tx.actor()],
                )
                .map_err(StoreError::from)?;
            TaskOutput::Begun(TaskRunId(connection.last_insert_rowid()))
        }
        // The copies have a history of their own (item 21); the audit log keeps who asked.
        TaskCommand::AskCopy { task, .. } if task.has_runs() => {
            return Err(refused(TaskRefusal::HasRuns));
        }
        TaskCommand::AskCopy { .. } => TaskOutput::Asked,
        TaskCommand::Finish { run, at, end } => {
            if !finish(connection, *run, *at, *end).map_err(StoreError::from)? {
                return Err(refused(TaskRefusal::NotOpen));
            }
            forget_old(connection, *run).map_err(StoreError::from)?;
            TaskOutput::Finished
        }
        TaskCommand::Interrupted { at } => {
            match interrupt(connection, None, *at).map_err(StoreError::from)? {
                // Refused, so that an ordinary start leaves nothing in the audit log.
                0 => return Err(refused(TaskRefusal::NothingOpen)),
                closed => TaskOutput::Interrupted(closed),
            }
        }
        // The line of the audit log is the hold, and what lets it go (clock.md, item 9).
        TaskCommand::HoldForClock(_) => TaskOutput::Clock,
        TaskCommand::ClockCameRight | TaskCommand::ConfirmClock { .. } => {
            if !crate::clock_hold::was_held(tx).map_err(StoreError::from)? {
                return Err(refused(TaskRefusal::ClockNotHeld));
            }
            TaskOutput::Clock
        }
    };
    Ok(WriteOutput::Tasks(output))
}

/// Whether the task was done on `day`: it claimed the day with its work, or a run of the day
/// ended well (item 8).
fn done_on(connection: &Connection, task: Task, day: Date) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM daily_runs WHERE name = ?1 AND day = ?2)
                 OR EXISTS (SELECT 1 FROM task_runs
                             WHERE task = ?1 AND day = ?2 AND outcome = 'done')",
        )?
        .query_row(params![task.as_str(), day.to_string()], |row| row.get(0))
}

/// Closes the open runs, of one task or of all, as interrupted; how many.
fn interrupt(
    connection: &Connection,
    task: Option<Task>,
    at: Timestamp,
) -> rusqlite::Result<usize> {
    connection.execute(
        "UPDATE task_runs SET outcome = 'interrupted', ended_at = ?2
         WHERE ended_at IS NULL AND (?1 IS NULL OR task = ?1)",
        params![task.map(Task::as_str), at.to_string()],
    )
}

/// Records the end of an open run; `false` when it is not open.
fn finish(
    connection: &Connection,
    run: TaskRunId,
    at: Timestamp,
    end: TaskEnd,
) -> rusqlite::Result<bool> {
    let count = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
    let changed = connection.execute(
        "UPDATE task_runs SET outcome = ?2, ended_at = ?3, handled = ?4, left_out = ?5
         WHERE id = ?1 AND ended_at IS NULL",
        params![
            run.0,
            if end.done { "done" } else { "failed" },
            at.to_string(),
            count(end.handled),
            count(end.left_out)
        ],
    )?;
    Ok(changed > 0)
}

/// Deletes the runs of the same task from more than [`KEPT_DAYS`] days before the day of
/// `run`, which stays (item 12).
///
/// Koha: `misc/cronjobs/cleanup_database.pl --jobs-days`.
fn forget_old(connection: &Connection, run: TaskRunId) -> rusqlite::Result<()> {
    let (task, day): (String, String) = connection
        .prepare_cached("SELECT task, day FROM task_runs WHERE id = ?1")?
        .query_row([run.0], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let oldest = day
        .parse::<Date>()
        .ok()
        .and_then(|day| day.checked_sub(KEPT_DAYS.days()).ok());
    // A day before the calendar begins has no older run to delete.
    if let Some(oldest) = oldest {
        connection.execute(
            "DELETE FROM task_runs WHERE task = ?1 AND day < ?2 AND id <> ?3",
            params![task, oldest.to_string(), run.0],
        )?;
    }
    Ok(())
}

/// The last day the task went through: the day it claimed, or that of its last run that
/// ended well (item 13).
pub(crate) fn last_day(connection: &Connection, task: Task) -> rusqlite::Result<Option<Date>> {
    let claimed: Option<String> = connection
        .prepare_cached("SELECT day FROM daily_runs WHERE name = ?1")?
        .query_row([task.as_str()], |row| row.get(0))
        .optional()?;
    let done: Option<String> = connection
        .prepare_cached(
            "SELECT day FROM task_runs WHERE task = ?1 AND outcome = 'done'
             ORDER BY id DESC LIMIT 1",
        )?
        .query_row([task.as_str()], |row| row.get(0))
        .optional()?;
    let day = |text: Option<String>| text.and_then(|text| text.parse::<Date>().ok());
    Ok(day(claimed).or_else(|| day(done)))
}

/// The day of the oldest run of `task` the history keeps.
fn first_try(connection: &Connection, task: Task) -> rusqlite::Result<Option<Date>> {
    connection
        .prepare_cached("SELECT day FROM task_runs WHERE task = ?1 ORDER BY id LIMIT 1")?
        .query_row([task.as_str()], |row| parsed(row, 0))
        .optional()
}

/// Most days off that a task makes up for.
const MOST_DAYS_OFF: usize = 60;

/// The days between the last one `task` went through and `today` on which this server ran no
/// task at all: it was off. A day with any other task is not one of them, since the library may
/// have turned `task` off, and neither is any day before the first run the history has
/// (docs/specs/operations/tasks.md, item 9a). The latest [`MOST_DAYS_OFF`], in order.
pub(crate) fn days_off(
    connection: &Connection,
    task: Task,
    today: Date,
) -> rusqlite::Result<Vec<Date>> {
    let mut ran =
        connection.prepare_cached("SELECT EXISTS (SELECT 1 FROM task_runs WHERE day = ?1)")?;
    let mut ran_on = |day: Date| -> rusqlite::Result<bool> {
        ran.query_row([day.to_string()], |row| row.get(0))
    };
    let Some(last) = last_day(connection, task)?.filter(|last| *last < today) else {
        return Ok(Vec::new());
    };
    if !ran_on(last)? {
        return Ok(Vec::new());
    }
    let mut off = Vec::new();
    for day in last.series(1.day()).skip(1).take_while(|day| *day < today) {
        if !ran_on(day)? {
            off.push(day);
        }
    }
    Ok(off.split_off(off.len().saturating_sub(MOST_DAYS_OFF)))
}

/// The columns of a run and where they come from, for [`run`].
const RUN: &str = "r.day, r.started_at, r.ended_at, r.outcome, r.handled, r.left_out, s.login
     FROM task_runs r LEFT JOIN staff_accounts s ON s.id = r.staff_id";

/// A run read with [`RUN`].
fn run(row: &Row<'_>) -> rusqlite::Result<TaskRun> {
    let started: Timestamp = parsed(row, 1)?;
    let ended: Option<Timestamp> = row
        .get::<_, Option<String>>(2)?
        .map(|_| parsed(row, 2))
        .transpose()?;
    let outcome = row
        .get::<_, Option<String>>(3)?
        .and_then(|name| TaskOutcome::from_name(&name));
    let count = |index| {
        row.get::<_, i64>(index)
            .map(|value| u64::try_from(value).unwrap_or(0))
    };
    Ok(TaskRun {
        day: parsed(row, 0)?,
        started,
        ended,
        outcome,
        handled: count(4)?,
        left_out: count(5)?,
        asked_by: row.get(6)?,
    })
}

/// The text of a column, parsed.
fn parsed<T>(row: &Row<'_>, index: usize) -> rusqlite::Result<T>
where
    T: std::str::FromStr,
    T::Err: std::error::Error + Send + Sync + 'static,
{
    row.get::<_, String>(index)?.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

impl TaskHistory for ElzevirStore {
    fn past(&self, task: Task) -> Result<TaskPast, TaskReadError> {
        self.readers()
            .read(|c| {
                let last = c
                    .prepare_cached(&format!(
                        "SELECT {RUN} WHERE r.task = ?1 ORDER BY r.id DESC LIMIT 1"
                    ))?
                    .query_row([task.as_str()], run)
                    .optional()?;
                Ok(TaskPast {
                    last,
                    last_done: last_day(c, task)?,
                    trouble: None,
                    first_try: first_try(c, task)?,
                })
            })
            .map_err(|error: rusqlite::Error| TaskReadError(error.to_string()))
    }

    fn runs(&self, ask: &RunsAsk) -> Result<RunsPage, TaskReadError> {
        const EVENTFUL: &str = "(handled > 0 OR left_out > 0
             OR outcome IN ('failed', 'interrupted'))";
        let count = |value: i64| usize::try_from(value).unwrap_or(0);
        let offset = ask.page.saturating_sub(1).saturating_mul(RUNS_PER_PAGE);
        self.readers()
            .read(|c| {
                let (kept, eventful) = c
                    .prepare_cached(&format!(
                        "SELECT count(*), count(*) FILTER (WHERE {EVENTFUL})
                         FROM task_runs WHERE task = ?1"
                    ))?
                    .query_row([ask.task.as_str()], |row| Ok((row.get(0)?, row.get(1)?)))?;
                let runs = c
                    .prepare_cached(&format!(
                        "SELECT {RUN} WHERE r.task = ?1 AND (?2 = 0 OR {EVENTFUL})
                         ORDER BY r.id DESC LIMIT ?3 OFFSET ?4"
                    ))?
                    .query_map(
                        params![
                            ask.task.as_str(),
                            ask.eventful,
                            i64::try_from(RUNS_PER_PAGE).unwrap_or(i64::MAX),
                            i64::try_from(offset).unwrap_or(i64::MAX)
                        ],
                        run,
                    )?
                    .collect::<rusqlite::Result<_>>()?;
                Ok(RunsPage {
                    runs,
                    kept: count(kept),
                    eventful: count(eventful),
                })
            })
            .map_err(|error: rusqlite::Error| TaskReadError(error.to_string()))
    }
}
